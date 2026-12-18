//! The guest's thread control block, owned by the loader and installed where control crosses into guest code
//! (docs/DECISIONS.md entry 555).
//!
//! `tcb` holds the Bionic layout and `Image::with_guest` is the boundary. The reason the block lives here rather than in each
//! example is entry 553: the object's stack-protector prologue reads `%fs:0x28`, and on Windows a process has no `%fs` base at
//! all, so a guest that reads its own canary faults at address `0x28` unless something has built the block. A row that
//! remembered to do it passed; every real guest would not.
//!
//! Two things this module gets right by construction, both measured earlier:
//!
//! - The block is per thread, because `%fs` is a register. A block built once at load and installed once is gone the first time
//!   the thread yields (docs/DECISIONS.md entry 153).
//! - On a host whose C library owns `%fs` - Linux here - nothing is written and nothing is restored: the guest reads the host's
//!   own block, which is where a Bionic guest on that host would read anyway, and overwriting it would break the host.

use std::cell::Cell;

/// The block for the current thread, or 0 where this host has no separate guest block.
#[cfg_attr(not(windows), allow(dead_code))]
fn block() -> usize {
    thread_local! {
        static BLOCK: Cell<usize> = const { Cell::new(0) };
    }
    BLOCK.with(|slot| {
        if slot.get() != 0 {
            return slot.get();
        }
        #[cfg(windows)]
        {
            let built = crate::sys::alloc(4096)
                .ok()
                .zip(crate::sys::alloc(4096).ok());
            if let Some((block, dtv)) = built {
                crate::tcb::init(block, dtv);
                slot.set(block);
            }
        }
        slot.get()
    })
}

// How deep the boundary is on this thread: 1 inside a guest call, 2 inside a guest call made from guest code. The depth is what
// tells a reentrancy bug from a clobber - an inner guard that restores "the previous base" can put back a value that was never the
// guest's, and the symptom would be exactly what entry 556 reported: a correct base at entry, a body that runs, and an epilogue
// that reads zero (docs/DECISIONS.md entry 557).
//
// One cell for both, declared once: the first version declared a `thread_local!` inside each of the two functions, so the writer
// and the reader had separate cells and the depth read back as one however deep it was. The nesting test caught it
// (docs/DECISIONS.md entry 557).
thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

fn depth() -> usize {
    DEPTH.with(|slot| slot.get())
}

/// The boundary's current nesting depth, for a caller that wants to print it: the write trace in `sys` names it on
/// every write, so a write made from inside the boundary can be told from one made outside it
/// (docs/DECISIONS.md entries 557 and 564).
pub fn nesting_depth() -> usize {
    depth()
}

fn set_depth(value: usize) {
    DEPTH.with(|slot| slot.set(value));
}

/// What the boundary did, for a line a run prints: the depth, the base written, the base read back immediately after the write, and
/// the base the thread had before.
pub struct Reading {
    pub depth: usize,
    pub written: u64,
    pub read_back: u64,
    pub previous: u64,
}

/// Control has crossed into guest code for as long as this value lives.
///
/// Dropping it restores the base the thread had before, so a guest that yields and comes back cannot leave the host running on
/// the guest's block.
pub struct Entered {
    #[cfg_attr(not(windows), allow(dead_code))]
    previous: u64,
    /// The depth this entry established, so the drop restores the depth it found rather than assuming zero.
    outer_depth: usize,
    /// The reading taken at entry, for a run that wants to print what the boundary did.
    pub reading: Reading,
    #[cfg(windows)]
    entered: bool,
}

impl Drop for Entered {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.entered {
            crate::sys::write_fs_base(self.previous);
        }
        set_depth(self.outer_depth);
    }
}

/// Install the guest's block for this thread, returning the value that restores the previous base when dropped.
pub fn enter() -> Entered {
    let outer_depth = depth();
    set_depth(outer_depth + 1);
    #[cfg(windows)]
    {
        let block = block();
        if block == 0 {
            return Entered {
                previous: 0,
                outer_depth,
                entered: false,
                reading: Reading {
                    depth: outer_depth + 1,
                    written: 0,
                    read_back: crate::sys::read_fs_base(),
                    previous: 0,
                },
            };
        }
        let previous = crate::sys::read_fs_base();
        crate::sys::write_fs_base(block as u64);
        // Read back inside the boundary, not after it: a write that did not take is invisible otherwise, which is what made entry
        // 555's failure ambiguous (docs/DECISIONS.md entries 555 and 557).
        let read_back = crate::sys::read_fs_base();
        Entered {
            previous,
            outer_depth,
            entered: true,
            reading: Reading {
                depth: outer_depth + 1,
                written: block as u64,
                read_back,
                previous,
            },
        }
    }
    #[cfg(not(windows))]
    {
        Entered {
            previous: 0,
            outer_depth,
            #[cfg(windows)]
            entered: false,
            reading: Reading {
                depth: outer_depth + 1,
                written: 0,
                read_back: crate::sys::read_fs_base(),
                previous: 0,
            },
        }
    }
}

/// The loader's block for this thread, 0 where this host's C library owns `%fs`.
pub fn block_base() -> u64 {
    #[cfg(windows)]
    {
        block() as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// The base this thread's guest code would read from, for a line that reports what the loader did.
pub fn installed_base() -> u64 {
    #[cfg(windows)]
    {
        block() as u64
    }
    #[cfg(not(windows))]
    {
        crate::sys::read_fs_base()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entering_and_leaving_leaves_the_host_base_where_it_was() {
        let before = crate::sys::read_fs_base();
        {
            let _entered = enter();
        }
        assert_eq!(before, crate::sys::read_fs_base());
    }

    #[test]
    fn a_nested_entry_reports_depth_two_and_restores_the_depth_it_found() {
        let outer = enter();
        assert_eq!(outer.reading.depth, 1, "the first entry is depth one");
        let inner = enter();
        assert_eq!(
            inner.reading.depth, 2,
            "an entry made from inside guest code is depth two"
        );
        drop(inner);
        drop(outer);
        let again = enter();
        assert_eq!(
            again.reading.depth, 1,
            "the depth goes back to what it was, not to zero by assumption"
        );
    }

    #[test]
    fn a_second_entry_uses_the_same_block() {
        let first = {
            let _entered = enter();
            installed_base()
        };
        let second = {
            let _entered = enter();
            installed_base()
        };
        assert_eq!(first, second);
    }
}
