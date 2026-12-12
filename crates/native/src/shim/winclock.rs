//! The host's clock on Windows, for the two POSIX calls the MSVC C runtime does not have
//! (docs/DECISIONS.md entry 90).
//!
//! `GetSystemTimePreciseAsFileTime` counts 100-nanosecond intervals since 1601-01-01, which is the same
//! clock the C runtime's `time` reads; `GetTickCount64` is the host's monotonic millisecond counter. The
//! two functions below turn those into the seconds-and-nanoseconds the object's `struct timespec` holds.
//! Nothing here is Bionic state: the values come from the host's own clock, and the layout is written by
//! the shim in the one place the object reads it.

#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

extern "system" {
    fn GetSystemTimePreciseAsFileTime(out: *mut FileTime);
    fn GetTickCount64() -> u64;
}

/// Seconds from 1601-01-01 to 1970-01-01, which is the offset between the host's file time and a Unix
/// timestamp.
const EPOCH_SECONDS: i64 = 11_644_473_600;

/// The wall clock, as (seconds since 1970, nanoseconds).
///
/// # Safety
///
/// Calls `GetSystemTimePreciseAsFileTime`, which is a Windows API and safe to call on any thread. The function is
/// `unsafe` because it is part of a `no_mangle` C surface a guest object links against, and a caller must be one that
/// expects the C ABI; there is no pointer argument and nothing here reads guest memory.
pub unsafe fn realtime() -> (i64, i64) {
    let mut ft = FileTime { low: 0, high: 0 };
    unsafe { GetSystemTimePreciseAsFileTime(&mut ft) };
    let ticks = (((ft.high as u64) << 32) | ft.low as u64) as i64;
    (
        ticks / 10_000_000 - EPOCH_SECONDS,
        (ticks % 10_000_000) * 100,
    )
}

/// The monotonic clock, as (seconds since boot, nanoseconds).
///
/// # Safety
///
/// Calls `GetTickCount64`, which is a Windows API and safe to call on any thread. As with [`realtime`], the `unsafe`
/// is the C surface rather than the body: no pointer crosses this boundary.
pub unsafe fn monotonic() -> (i64, i64) {
    let ms = unsafe { GetTickCount64() };
    ((ms / 1000) as i64, ((ms % 1000) * 1_000_000) as i64)
}
