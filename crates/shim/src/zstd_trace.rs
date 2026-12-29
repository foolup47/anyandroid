//! The four `ZSTD_trace_*` names, which are hooks rather than libzstd entry points.
//!
//! `ZSTD_trace_compress_begin`, `ZSTD_trace_compress_end`, `ZSTD_trace_decompress_begin` and `ZSTD_trace_decompress_end`
//! are declared by libzstd and *defined by the application*: libzstd calls them when tracing is compiled in, and a
//! program that does not want tracing leaves them undefined or defines them to do nothing. A guest that imports them is
//! a guest whose libzstd expects the application to provide them, and this shim is the application side of that ABI.
//!
//! So these are implemented, and what they implement is "tracing is not installed": each one records that it was called
//! and returns 0, which is what libzstd's own weak default does. They are not a forwarding to the host, because the host
//! has no such symbols, and they are not a trap, because a guest's compress call must not stop for a trace hook it never
//! asked to have (docs/DECISIONS.md entry 360).
//!
//! The counters exist so the row can show the hooks being reached rather than assumed: `anyandroid_zstd_trace_counts`
//! is ours, and it answers how many times each hook was called since the process started.

use std::sync::atomic::{AtomicUsize, Ordering};

static COMPRESS_BEGIN: AtomicUsize = AtomicUsize::new(0);
static COMPRESS_END: AtomicUsize = AtomicUsize::new(0);
static DECOMPRESS_BEGIN: AtomicUsize = AtomicUsize::new(0);
static DECOMPRESS_END: AtomicUsize = AtomicUsize::new(0);

#[no_mangle]
pub extern "sysv64" fn ZSTD_trace_compress_begin(_cctx: *const std::ffi::c_void) -> u64 {
    COMPRESS_BEGIN.fetch_add(1, Ordering::Relaxed);
    0
}

/// `void ZSTD_trace_compress_end(ZSTD_TraceCtx ctx, ZSTD_Trace const* trace)`. The first version of this took four
/// arguments and returned a value, which would have corrupted the guest's stack the first time libzstd called it
/// (docs/DECISIONS.md entry 363).
#[no_mangle]
pub extern "sysv64" fn ZSTD_trace_compress_end(_ctx: u64, _trace: *const std::ffi::c_void) {
    COMPRESS_END.fetch_add(1, Ordering::Relaxed);
}

#[no_mangle]
pub extern "sysv64" fn ZSTD_trace_decompress_begin(_dctx: *const std::ffi::c_void) -> u64 {
    DECOMPRESS_BEGIN.fetch_add(1, Ordering::Relaxed);
    0
}

#[no_mangle]
pub extern "sysv64" fn ZSTD_trace_decompress_end(_ctx: u64, _trace: *const std::ffi::c_void) {
    DECOMPRESS_END.fetch_add(1, Ordering::Relaxed);
}

/// How many times each hook has been called, in the order the four are named above. Ours, for the row.
#[no_mangle]
pub extern "C" fn anyandroid_zstd_trace_counts(out: *mut usize, capacity: usize) -> usize {
    let counts = [
        COMPRESS_BEGIN.load(Ordering::Relaxed),
        COMPRESS_END.load(Ordering::Relaxed),
        DECOMPRESS_BEGIN.load(Ordering::Relaxed),
        DECOMPRESS_END.load(Ordering::Relaxed),
    ];
    if out.is_null() || capacity < counts.len() {
        return 0;
    }
    unsafe { std::ptr::copy_nonoverlapping(counts.as_ptr(), out, counts.len()) };
    counts.len()
}
