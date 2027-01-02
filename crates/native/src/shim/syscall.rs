//! `syscall`, for one number only (docs/DECISIONS.md entry 146).
//!
//! The object's own C++ runtime calls `syscall(186)` from `__cxa_guard_acquire` to learn the calling thread's
//! id, which is the first name both JNI value calls reach. This is not a Linux syscall emulator: 186 is
//! `SYS_gettid` on x86_64 Linux and it is the only number this function answers. Any other number prints the
//! number and ends the process through the shim's own abort path, so the next stop is named. A `syscall` that
//! returned zero for every number would send the object down branches that never happened.
//!
//! The id is the host's. On a Linux host it is what the kernel's `gettid` returns for this thread. On a
//! Windows host it is `GetCurrentThreadId`, which is a different number space and says nothing about what a
//! Linux kernel would have answered. The object uses the value only to tell threads apart in a guard.

use super::{Entry, SYSCALL};

/// `SYS_gettid` on x86_64 Linux, the one number this shim answers.
pub const SYS_GETTID: i64 = 186;

/// The host's id for the calling thread, or `None` on a host this shim has no answer for.
fn host_thread_id() -> Option<i64> {
    #[cfg(target_os = "linux")]
    {
        extern "C" {
            #[link_name = "syscall"]
            fn host_syscall(number: i64, ...) -> i64;
        }
        Some(unsafe { host_syscall(SYS_GETTID) })
    }
    #[cfg(windows)]
    {
        extern "system" {
            fn GetCurrentThreadId() -> u32;
        }
        Some(unsafe { GetCurrentThreadId() } as i64)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// `long syscall(long number, ...)`. The object calls it with the System V convention and passes the number in
/// the first register; the arguments after it are ignored because 186 takes none.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn syscall(number: i64, a: i64, b: i64, c: i64) -> i64 {
    // The three arguments are read and printed even though the one number this shim answers takes none: the guest writes them
    // in registers the convention already carries, so reading them changes nothing, and on the call that is not 186 they are
    // the only thing that would name what the guest was asking the kernel for (docs/DECISIONS.md entry 941).
    crate::shim::trace_args::note(
        "syscall",
        &format!("number {number} args {a:#x} {b:#x} {c:#x}"),
    );
    if number == SYS_GETTID {
        if let Some(id) = host_thread_id() {
            return id;
        }
        super::own::fail(
            "syscall",
            "number 186 (gettid) was asked for on a host this shim has no thread id for",
        );
    }
    super::own::fail(
        "syscall",
        &format!(
            "number {number} is not implemented: this shim answers only 186 (gettid) and refuses every other number by name rather than returning a value nothing checked"
        ),
    )
}

pub fn entries() -> Vec<Entry> {
    vec![Entry {
        name: "syscall",
        addr: syscall as *const () as usize,
        shape: SYSCALL,
    }]
}
