//! A fixed-size ring of the host calls this process made, so a run that dies can say which call came before the loss
//! (docs/DECISIONS.md entry 574).
//!
//! The value row loses its `%fs` base at an iteration that moves, on one thread, with no exception and no write from
//! our own writer. The platform loses a user-written base across a real wait - measured at 200 of 200 for a one
//! millisecond sleep and 0 of 2000 for a yield - but nothing yet says **which call in the guest's actual path waits**.
//! Choosing that call by reasoning about where calls ought to go is how a control ends up measuring the wrong thing, so
//! this records the calls that do happen and lets the failing run name one.
//!
//! Three constraints, each of them from a defect this project has already paid for:
//!   * **fixed size, no allocation**: the ring is a static array indexed by a counter, so recording costs a store and
//!     cannot fail, allocate, or take a lock;
//!   * **it never calls into the host**: the only host call in this module is the dump itself, and that runs from the
//!     fault handler after the process has already gone wrong;
//!   * **the dump outlives the process**: the file is opened when the row starts and the handle is kept, so the handler
//!     writes to a handle rather than opening, formatting or flushing anything. A dump that lives only in the dying
//!     process's buffer is the "collector that prints nothing" defect in another costume.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// How many calls the ring holds. A guest that is about to lose its base has made its last calls within microseconds,
/// so the tail is what matters and a deeper ring would only cost memory.
pub const CAPACITY: usize = 256;

static TICKS: [AtomicU64; CAPACITY] = [const { AtomicU64::new(0) }; CAPACITY];
static NAME_PTRS: [AtomicUsize; CAPACITY] = [const { AtomicUsize::new(0) }; CAPACITY];
static NAME_LENS: [AtomicUsize; CAPACITY] = [const { AtomicUsize::new(0) }; CAPACITY];
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A read of the processor's time stamp counter: monotonic, no allocation and no host call, which is what a tick has to
/// be to be usable here.
#[inline]
fn tick() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: `_rdtsc` reads a register and touches no memory.
        unsafe { core::arch::x86_64::_rdtsc() }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

/// Record one host call by name. The name must be a `&'static str`, so recording never copies it.
#[inline]
pub fn record(name: &'static str) {
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let slot = (sequence as usize) % CAPACITY;
    NAME_PTRS[slot].store(name.as_ptr() as usize, Ordering::Relaxed);
    NAME_LENS[slot].store(name.len(), Ordering::Relaxed);
    TICKS[slot].store(tick(), Ordering::Relaxed);
}

/// How many calls have been recorded, including ones the ring has since overwritten.
pub fn recorded() -> u64 {
    NEXT.load(Ordering::Relaxed)
}

/// The recorded calls in the order they happened, as `(name, tick)`, oldest first. A reader that wants only the tail
/// takes the last few.
pub fn snapshot() -> ([&'static str; CAPACITY], [u64; CAPACITY], usize) {
    let total = NEXT.load(Ordering::Relaxed);
    let count = core::cmp::min(total as usize, CAPACITY);
    let mut names: [&'static str; CAPACITY] = [""; CAPACITY];
    let mut ticks = [0u64; CAPACITY];
    let first = total.saturating_sub(count as u64);
    for offset in 0..count {
        let sequence = first + offset as u64;
        let slot = (sequence as usize) % CAPACITY;
        let ptr = NAME_PTRS[slot].load(Ordering::Relaxed);
        let len = NAME_LENS[slot].load(Ordering::Relaxed);
        // SAFETY: every name stored here is a `&'static str` whose bytes live for the process's life, and the pair is
        // written before the tick that marks the slot as used.
        names[offset] = if ptr == 0 {
            ""
        } else {
            unsafe {
                core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr as *const u8, len))
            }
        };
        ticks[offset] = TICKS[slot].load(Ordering::Relaxed);
    }
    (names, ticks, count)
}

#[cfg(windows)]
mod file {
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicUsize, Ordering};

    unsafe extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *const c_void,
            creation: u32,
            flags: u32,
            template: *mut c_void,
        ) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            buffer: *const u8,
            to_write: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn FlushFileBuffers(file: *mut c_void) -> i32;
        fn CloseHandle(file: *mut c_void) -> i32;
    }

    /// The handle the dump writes to, opened once at the start of the row so the fault handler only has to write.
    static HANDLE: AtomicUsize = AtomicUsize::new(0);

    /// Open the dump file for writing, creating or truncating it. Called before any guest code runs.
    pub fn open(path: &str) -> bool {
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.push(0);
        // GENERIC_WRITE = 0x4000_0000, FILE_SHARE_READ = 1, CREATE_ALWAYS = 2, FILE_ATTRIBUTE_NORMAL = 0x80.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0x4000_0000,
                1,
                core::ptr::null(),
                2,
                0x80,
                core::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle as usize == usize::MAX {
            return false;
        }
        HANDLE.store(handle as usize, Ordering::SeqCst);
        true
    }

    /// Write one slice to the dump, with no allocation: the caller hands over a stack buffer.
    fn write(bytes: &[u8]) {
        let handle = HANDLE.load(Ordering::SeqCst) as *mut c_void;
        if handle.is_null() {
            return;
        }
        let mut written = 0u32;
        unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                core::ptr::null_mut(),
            );
        }
    }

    /// Write the ring, then flush it. Safe to call from a vectored exception handler: no allocation, no lock, and the
    /// handle is already open.
    pub fn dump(label: &str) {
        write(b"host calls recorded before the fault, oldest first:\n");
        let (names, ticks, count) = super::snapshot();
        let mut line = [0u8; 128];
        for index in 0..count {
            let mut len = 0usize;
            let mut push = |bytes: &[u8]| {
                for byte in bytes {
                    if len < line.len() {
                        line[len] = *byte;
                        len += 1;
                    }
                }
            };
            push(label.as_bytes());
            push(b" #");
            push_uint(&mut push, index as u64);
            push(b" ");
            push(names[index].as_bytes());
            push(b" at tick ");
            push_uint(&mut push, ticks[index]);
            push(b"\n");
            write(&line[..len]);
        }
        write(b"end of the host-call dump\n");
        let handle = HANDLE.load(Ordering::SeqCst) as *mut c_void;
        if !handle.is_null() {
            unsafe {
                FlushFileBuffers(handle);
            }
        }
    }

    fn push_uint(push: &mut impl FnMut(&[u8]), mut value: u64) {
        let mut digits = [0u8; 20];
        let mut at = digits.len();
        if value == 0 {
            at -= 1;
            digits[at] = b'0';
        }
        while value > 0 {
            at -= 1;
            digits[at] = b'0' + (value % 10) as u8;
            value /= 10;
        }
        push(&digits[at..]);
    }

    /// Close the dump file, at the end of a run that survived.
    pub fn close() {
        let handle = HANDLE.swap(0, Ordering::SeqCst) as *mut c_void;
        if !handle.is_null() {
            unsafe {
                CloseHandle(handle);
            }
        }
    }
}

#[cfg(windows)]
pub use file::{close as close_dump, dump as dump_ring, open as open_dump};

/// Off Windows there is no fault handler in this process and no dump file: the row prints its own ring instead.
#[cfg(not(windows))]
pub fn open_dump(_path: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn dump_ring(_label: &str) {}

#[cfg(not(windows))]
pub fn close_dump() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_keeps_the_order_and_wraps() {
        let before = recorded();
        record("first");
        record("second");
        let (names, _ticks, count) = snapshot();
        assert!(count >= 2);
        assert_eq!(names[count - 2], "first");
        assert_eq!(names[count - 1], "second");
        for _ in 0..(CAPACITY + 5) {
            record("wrapped");
        }
        let (names, _ticks, count) = snapshot();
        assert_eq!(count, CAPACITY, "the ring holds at most CAPACITY entries");
        assert_eq!(names[count - 1], "wrapped");
        assert!(recorded() >= before + CAPACITY as u64);
    }
}
