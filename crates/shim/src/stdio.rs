//! The standard streams, as bionic-shaped data of our own rather than host `FILE*`s.
//!
//! The measurement that decided this (docs/NATIVE_SHIM_SPIKE.md, 3.3): the stream pointer a guest passes is equal
//! to none of the objects a shim exports when those objects are host `FILE*`s, it is not a glibc `FILE`, and a copy
//! relocation freezes whatever the shim's data segment holds at load time, before any constructor can assign it. So
//! the streams are data of ours with the descriptor where bionic keeps it, and the calls are implemented over the
//! descriptor.
//!
//! The visible layout, and what a guest sees when it reads a field we did not model, is the decision written down
//! in docs/NATIVE_SHIM_PLAN.md section 4: the fields bionic's headers expose are modelled, the rest reads as zero,
//! and a change to this layout gets a row and a line in docs/DECISIONS.md.

use crate::forward::host_write;

/// bionic's `FILE` is 152 bytes on a 64-bit target. The fields a guest can see are the ones its headers expose; the
/// rest is ours and reads as zero.
#[repr(C)]
pub struct File {
    /// 0: read pointer
    pub p: *mut u8,
    /// 8: read count
    pub r: i32,
    /// 12: write count
    pub w: i32,
    /// 16: flags
    pub flags: i16,
    /// 18: the descriptor, where bionic puts it
    pub file: i16,
    /// 24: buffer base
    pub bf_base: *mut u8,
    /// 32: buffer size
    pub bf_size: i32,
    /// 36: line buffered size
    pub lbfsize: i32,
    /// 40..152: the rest of bionic's struct, not modelled
    opaque: [u8; 112],
}

const FILE_SIZE: usize = 152;
const _: () = assert!(std::mem::size_of::<File>() == FILE_SIZE);

impl File {
    const fn stream(fd: i16) -> File {
        File {
            p: std::ptr::null_mut(),
            r: 0,
            w: 0,
            flags: 0,
            file: fd,
            bf_base: std::ptr::null_mut(),
            bf_size: 0,
            lbfsize: 0,
            opaque: [0; 112],
        }
    }
}

/// bionic's static stream array: `FILE __sF[3]`, which is what a guest that was compiled against bionic's headers
/// actually reaches, and the reason a guest passed a stream this shim did not recognise. The three named streams
/// point into this array, so there is one object per descriptor and no second one to write through.
#[no_mangle]
pub static mut __sF: [File; 3] = [File::stream(0), File::stream(1), File::stream(2)];

/// The three stream objects, exported as data so a copy relocation resolves to something real.
#[no_mangle]
pub static mut stdin: *mut File = &raw mut __sF as *mut File;
#[no_mangle]
pub static mut stdout: *mut File = unsafe { &raw mut __sF[1] };
#[no_mangle]
pub static mut stderr: *mut File = unsafe { &raw mut __sF[2] };

/// The descriptor a stream stands for, or -1 when this is not one of our objects.
// One table of the streams this shim owns, in one place, because there were two ownership rules and they disagreed:
// this file accepted only __sF[0..3] and trapped on anything else, while the C side read the descriptor word out of
// whatever pointer it was handed without checking ownership at all. A stream the shim's own fopen returned was then a
// trap on the Rust path and a silent success on the C path (docs/DECISIONS.md entry 287).
//
// The table is here because the static streams are here; the C side calls these three functions.
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/* One limit, stated once. The shim owns the three static streams plus one entry per slot of the C side's fopen
 * pool, and that pool is the same number: a guest can hold SHIM_FOPEN_POOL open streams at once, and the next
 * `fopen` returns NULL with EMFILE the way a real libc reports a full descriptor table. The two constants live one
 * per language because the pool is a static array in C and this is the table in Rust; build-shim.sh fails the build
 * if they disagree, so the limit cannot drift the way the two ownership rules did (docs/DECISIONS.md entry 287). */
const SHIM_FOPEN_POOL: usize = 64;
const OWNED_MAX: usize = SHIM_FOPEN_POOL;
/// One slot is bionic's 152-byte FILE. The pool lives here rather than in C so that slot allocation and the table
/// that records the stream are the same owner under the same lock: the C side's pool had its own `open_used` array
/// with no lock, and two threads could take the same slot (docs/DECISIONS.md entry 289).
const SHIM_FILE_BYTES: usize = 152;
#[repr(align(8))]
struct Slot(#[allow(dead_code)] [u8; SHIM_FILE_BYTES]);
static mut POOL: [Slot; SHIM_FOPEN_POOL] = [const { Slot([0; SHIM_FILE_BYTES]) }; SHIM_FOPEN_POOL];
static mut SLOT_USED: [bool; SHIM_FOPEN_POOL] = [false; SHIM_FOPEN_POOL];
static mut OWNED_PTR: [*mut core::ffi::c_void; OWNED_MAX] = [core::ptr::null_mut(); OWNED_MAX];
static mut OWNED_FD: [i32; OWNED_MAX] = [0; OWNED_MAX];
static OWNED_LEN: AtomicUsize = AtomicUsize::new(0);
static LOCK: AtomicBool = AtomicBool::new(false);

fn lock() {
    while LOCK
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}
fn unlock() {
    LOCK.store(false, Ordering::Release);
}

/// The descriptor of a stream this shim owns, or -1. Nothing outside the table is ever dereferenced: a pointer the
/// shim did not hand out is not a FILE, and reading a descriptor out of it would be the plausible wrong value the
/// rest of this tree refuses.
#[no_mangle]
pub extern "C" fn shim_stream_fd(stream: *mut core::ffi::c_void) -> i32 {
    if stream.is_null() {
        return -1;
    }
    for i in 0..3usize {
        let slot: *mut File = unsafe { (&raw mut __sF).cast::<File>().add(i) };
        if std::ptr::eq(stream, slot.cast::<core::ffi::c_void>()) {
            return i as i32;
        }
    }
    let mut found = -1;
    unsafe {
        lock();
        let n = OWNED_LEN.load(Ordering::Relaxed);
        for i in 0..n {
            if OWNED_PTR[i] == stream {
                found = OWNED_FD[i];
                break;
            }
        }
        unlock();
    }
    found
}

/// Take a free pool slot and record it in the table, in one critical section. Returns the zeroed slot, or null when
/// every slot is in use - the caller closes its descriptor and reports EMFILE. There is no window between choosing a
/// slot and recording it, which is the window the C pool had.
#[no_mangle]
// The index is the slot number, and the slot number is what the pointer arithmetic below needs; iterating the flags
// would give a reference into a `static mut`, which is the thing this function exists to avoid.
#[allow(clippy::needless_range_loop)]
pub extern "C" fn shim_stream_alloc(fd: i32) -> *mut core::ffi::c_void {
    let mut out: *mut core::ffi::c_void = core::ptr::null_mut();
    unsafe {
        lock();
        let n = OWNED_LEN.load(Ordering::Relaxed);
        if n < OWNED_MAX {
            for i in 0..SHIM_FOPEN_POOL {
                if !SLOT_USED[i] {
                    SLOT_USED[i] = true;
                    let base: *mut u8 = (&raw mut POOL).cast::<u8>();
                    let slot = base.add(i * SHIM_FILE_BYTES);
                    core::ptr::write_bytes(slot, 0, SHIM_FILE_BYTES);
                    OWNED_PTR[n] = slot.cast::<core::ffi::c_void>();
                    OWNED_FD[n] = fd;
                    OWNED_LEN.store(n + 1, Ordering::Relaxed);
                    out = slot.cast::<core::ffi::c_void>();
                    break;
                }
            }
        }
        unlock();
    }
    out
}

/// How many streams a guest can still open. Read by the row that proves the limit and the pool under threads.
#[no_mangle]
pub extern "C" fn shim_stream_free_slots() -> i32 {
    lock();
    let free = (OWNED_MAX - OWNED_LEN.load(Ordering::Relaxed)) as i32;
    unlock();
    free
}

/// Enter a stream this shim hands out. Returns 0, or -1 when the table is full - a caller that cannot be recorded must
/// not hand the stream out, because an unrecorded stream is one every stream call would refuse.
#[no_mangle]
pub extern "C" fn shim_stream_register(stream: *mut core::ffi::c_void, fd: i32) -> i32 {
    let mut rc = -1;
    unsafe {
        lock();
        let n = OWNED_LEN.load(Ordering::Relaxed);
        if n < OWNED_MAX {
            OWNED_PTR[n] = stream;
            OWNED_FD[n] = fd;
            OWNED_LEN.store(n + 1, Ordering::Relaxed);
            rc = 0;
        }
        unlock();
    }
    rc
}

/// Remove a stream that was closed. Returns 0 when it was ours, -1 when it was not.
#[no_mangle]
pub extern "C" fn shim_stream_release(stream: *mut core::ffi::c_void) -> i32 {
    let mut rc = -1;
    unsafe {
        lock();
        let n = OWNED_LEN.load(Ordering::Relaxed);
        for i in 0..n {
            if OWNED_PTR[i] == stream {
                let base: *mut u8 = (&raw mut POOL).cast::<u8>();
                let at = OWNED_PTR[i].cast::<u8>();
                if at >= base && at < base.add(SHIM_FOPEN_POOL * SHIM_FILE_BYTES) {
                    let off = at.offset_from(base) as usize;
                    SLOT_USED[off / SHIM_FILE_BYTES] = false;
                }
                let last = n - 1;
                OWNED_PTR[i] = OWNED_PTR[last];
                OWNED_FD[i] = OWNED_FD[last];
                OWNED_LEN.store(last, Ordering::Relaxed);
                rc = 0;
                break;
            }
        }
        unlock();
    }
    rc
}

unsafe fn fd_of(stream: *mut File) -> i32 {
    let fd = shim_stream_fd(stream.cast::<core::ffi::c_void>());
    if fd >= 0 {
        return fd;
    }
    // Not one of ours: a guest's own object. We cannot know its descriptor, and guessing one would be a plausible
    // wrong value, so this is a trap rather than a fallback.
    crate::trap::trap("stream not owned by this shim")
}

#[no_mangle]
pub unsafe extern "C" fn fwrite(
    ptr: *const u8,
    size: usize,
    nmemb: usize,
    stream: *mut File,
) -> usize {
    let fd = fd_of(stream);
    if fd < 0 || size == 0 || nmemb == 0 {
        return 0;
    }
    let total = size.saturating_mul(nmemb);
    let mut done = 0usize;
    while done < total {
        let n = host_write(fd, ptr.add(done), total - done);
        if n <= 0 {
            break;
        }
        done += n as usize;
    }
    done.checked_div(size).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn fputs(s: *const u8, stream: *mut File) -> i32 {
    if s.is_null() {
        return -1;
    }
    let mut len = 0usize;
    while *s.add(len) != 0 {
        len += 1;
    }
    let wrote = fwrite(s, 1, len, stream);
    if wrote == len {
        0
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn fputc(c: i32, stream: *mut File) -> i32 {
    let byte = (c & 0xff) as u8;
    let wrote = fwrite(&byte, 1, 1, stream);
    if wrote == 1 {
        c & 0xff
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn fflush(stream: *mut File) -> i32 {
    if stream.is_null() {
        // Flushing everything is legal in C and there is nothing buffered here: every write went straight to the
        // descriptor.
        return 0;
    }
    let _ = fd_of(stream);
    0
}

#[no_mangle]
pub unsafe extern "C" fn feof(_stream: *mut File) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "C" fn ferror(_stream: *mut File) -> i32 {
    0
}

/// The layout a guest sees, for the row that asserts it.
#[allow(dead_code)]
pub const VISIBLE_FIELDS: [(&str, usize, usize); 4] =
    [("p", 0, 8), ("r", 8, 4), ("flags", 16, 2), ("file", 18, 2)];

/// The size of the object this shim calls a `FILE`, for the row that compares `&__sF[2]` against `stderr`. The row
/// reads the stride from here rather than from a literal so a layout change fails it for the right reason.
#[no_mangle]
pub extern "C" fn shim_file_size() -> usize {
    std::mem::size_of::<File>()
}
