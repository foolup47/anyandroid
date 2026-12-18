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

use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// How many calls the ring holds. A guest that is about to lose its base has made its last calls within microseconds,
/// so the tail is what matters and a deeper ring would only cost memory.
pub const CAPACITY: usize = 256;

static TICKS: [AtomicU64; CAPACITY] = [const { AtomicU64::new(0) }; CAPACITY];
static VALUES: [AtomicU64; CAPACITY] = [const { AtomicU64::new(0) }; CAPACITY];
static THREADS: [AtomicU32; CAPACITY] = [const { AtomicU32::new(0) }; CAPACITY];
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
    record_with(name, 0);
}

/// Record one event with a value that matters to the reader: a base write records the base it wrote, so a dump shows
/// **which** base went in and not only that one did. The thread is recorded with every entry, because a base written on
/// one thread and lost on another is a different defect from the one being chased (docs/DECISIONS.md entry 575).
#[inline]
pub fn record_with(name: &'static str, value: u64) {
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let slot = (sequence as usize) % CAPACITY;
    NAME_PTRS[slot].store(name.as_ptr() as usize, Ordering::Relaxed);
    NAME_LENS[slot].store(name.len(), Ordering::Relaxed);
    VALUES[slot].store(value, Ordering::Relaxed);
    THREADS[slot].store(crate::fault::thread_id(), Ordering::Relaxed);
    TICKS[slot].store(tick(), Ordering::Relaxed);
}

/// How many calls have been recorded, including ones the ring has since overwritten.
pub fn recorded() -> u64 {
    NEXT.load(Ordering::Relaxed)
}

/// The recorded calls in the order they happened, as `(name, tick)`, oldest first. A reader that wants only the tail
/// takes the last few.
pub fn snapshot() -> ([&'static str; CAPACITY], [u64; CAPACITY], usize) {
    let (names, ticks, _values, _threads, count) = snapshot_full();
    (names, ticks, count)
}

/// The whole ring: names, ticks, the value each entry carried and the thread that recorded it.
pub fn snapshot_full() -> (
    [&'static str; CAPACITY],
    [u64; CAPACITY],
    [u64; CAPACITY],
    [u32; CAPACITY],
    usize,
) {
    let total = NEXT.load(Ordering::Relaxed);
    let count = core::cmp::min(total as usize, CAPACITY);
    let mut names: [&'static str; CAPACITY] = [""; CAPACITY];
    let mut ticks = [0u64; CAPACITY];
    let mut values = [0u64; CAPACITY];
    let mut threads = [0u32; CAPACITY];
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
        values[offset] = VALUES[slot].load(Ordering::Relaxed);
        threads[offset] = THREADS[slot].load(Ordering::Relaxed);
    }
    (names, ticks, values, threads, count)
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
    pub fn dump(label: &str, fault_thread: u32) {
        // The count this writer sees, printed before it writes anything (docs/DECISIONS.md entry 579). A run reported
        // one event recorded and an empty dump in the same process, so the two candidates are separated by one number:
        // 0 here means the binary holds two instances of the ring and this dump reads the other one, and a non-zero
        // count here with no entry written means the iteration or the formatting is what is broken.
        {
            let (_, _, _, _, seen) = super::snapshot_full();
            let mut head = [0u8; 96];
            let mut len = 0usize;
            {
                let mut push = |bytes: &[u8]| {
                    for byte in bytes {
                        if len < head.len() {
                            head[len] = *byte;
                            len += 1;
                        }
                    }
                };
                push(b"ring: ");
                push_uint(&mut push, seen as u64);
                push(b" entries as this writer sees them\n");
            }
            write(&head[..len]);
        }
        write(b"host calls recorded before the fault, oldest first:\n");
        let (names, ticks, values, threads, count) = super::snapshot_full();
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
            push(b" value 0x");
            push_hex(&mut push, values[index]);
            push(b" on thread ");
            push_uint(&mut push, threads[index] as u64);
            push(b" at tick ");
            push_uint(&mut push, ticks[index]);
            push(b"\n");
            write(&line[..len]);
        }
        // The comparison that decides which defect this is: a base written on one thread and lost on another is not the
        // same fault as a base lost on the thread that wrote it (docs/DECISIONS.md entry 575).
        let mut last_write_thread = u32::MAX;
        for index in (0..count).rev() {
            if names[index] == "write_fs_base" {
                last_write_thread = threads[index];
                break;
            }
        }
        let mut line = [0u8; 160];
        let mut len = 0usize;
        {
            let mut push = |bytes: &[u8]| {
                for byte in bytes {
                    if len < line.len() {
                        line[len] = *byte;
                        len += 1;
                    }
                }
            };
            if last_write_thread == u32::MAX {
                push(b"the ring holds no base write, so there is nothing to compare the faulting thread with\n");
            } else {
                push(b"the last base write in the ring was on thread ");
                push_uint(&mut push, last_write_thread as u64);
                push(b", this fault is on thread ");
                push_uint(&mut push, fault_thread as u64);
                push(b", same thread: ");
                push(if last_write_thread == fault_thread {
                    b"yes"
                } else {
                    b"NO"
                });
                push(b"\n");
            }
        }
        write(&line[..len]);
        write(b"end of the host-call dump\n");
        let handle = HANDLE.load(Ordering::SeqCst) as *mut c_void;
        if !handle.is_null() {
            unsafe {
                FlushFileBuffers(handle);
            }
        }
    }

    fn push_hex(push: &mut impl FnMut(&[u8]), value: u64) {
        let mut digits = [0u8; 16];
        for (position, digit) in digits.iter_mut().enumerate() {
            let nibble = ((value >> (4 * (15 - position))) & 0xf) as u8;
            *digit = if nibble < 10 {
                b'0' + nibble
            } else {
                b'a' + nibble - 10
            };
        }
        push(&digits);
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
pub fn dump_ring(_label: &str, _fault_thread: u32) {}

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
