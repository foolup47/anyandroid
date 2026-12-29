//! `ALooper`: a per-thread looper that can wait for a timeout and has nothing to report.
//!
//! The three names the census carries are `ALooper_prepare`, `ALooper_forThread` and `ALooper_pollOnce`. A looper is
//! where a guest waits for events from sources it registered with `ALooper_addFd`, and this guest registers none - the
//! name is not in the census - so a poll can only time out. That is implemented honestly rather than faked:
//!
//! - `ALooper_prepare` makes the thread's looper and answers it; a second call answers the same one.
//! - `ALooper_forThread` answers the thread's looper, or null before one was prepared.
//! - `ALooper_pollOnce` waits for the timeout and answers `ALOOPER_POLL_TIMEOUT`, with the descriptor and event outputs
//!   set to "nothing". An infinite wait is refused with `ALOOPER_POLL_ERROR` and a line, because with no source
//!   registered an infinite wait can never be satisfied and blocking forever would be a hang, not a wait
//!   (docs/DECISIONS.md entry 358).

use std::cell::Cell;
use std::ffi::c_void;
use std::time::Duration;

const ALOOPER_POLL_TIMEOUT: i32 = -3;
const ALOOPER_POLL_ERROR: i32 = -4;

thread_local! {
    /// The handle this thread's looper answers with. A nonzero value means one was prepared.
    static LOOPER: Cell<usize> = const { Cell::new(0) };
    static NEXT_LOOPER: Cell<usize> = const { Cell::new(1) };
}

#[no_mangle]
pub extern "sysv64" fn ALooper_prepare(_options: i32) -> *mut c_void {
    LOOPER.with(|looper| {
        if looper.get() == 0 {
            looper.set(NEXT_LOOPER.with(|next| {
                let handle = next.get();
                next.set(handle + 1);
                handle
            }));
        }
        looper.get() as *mut c_void
    })
}

#[no_mangle]
pub extern "sysv64" fn ALooper_forThread() -> *mut c_void {
    LOOPER.with(|looper| looper.get() as *mut c_void)
}

#[no_mangle]
pub extern "sysv64" fn ALooper_pollOnce(
    timeout_millis: i32,
    out_fd: *mut i32,
    out_events: *mut i32,
    out_data: *mut *mut c_void,
) -> i32 {
    if !out_fd.is_null() {
        unsafe { *out_fd = -1 };
    }
    if !out_events.is_null() {
        unsafe { *out_events = 0 };
    }
    if !out_data.is_null() {
        unsafe { *out_data = std::ptr::null_mut() };
    }
    if timeout_millis < 0 {
        println!("shim: ALooper_pollOnce: an infinite wait was refused, because this shim registers no event source");
        return ALOOPER_POLL_ERROR;
    }
    if timeout_millis > 0 {
        std::thread::sleep(Duration::from_millis(timeout_millis as u64));
    }
    ALOOPER_POLL_TIMEOUT
}
