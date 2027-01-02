//! The first calls of a kind, printed with their arguments, and then a line that says the trace stopped.
//!
//! The DLL has the same module for the same reason: the export trace named a cycle of `pthread_mutex_lock` and `syscall` and
//! nothing about what either was doing, and the question is whether the lock blocks and returns success while the guest's
//! guard never engages (docs/DECISIONS.md entry 941).
//!
//! Why it stops: an instrument that prints on every call changes the stack it is measuring, and the death this exists to
//! explain is a stack overflow. The stop is printed rather than implied, so a log without it says the run died before the cap.

use std::sync::atomic::{AtomicUsize, Ordering};

/// How many calls of one kind are printed before the trace stops.
pub const LIMIT: usize = 40;

/// Print one call, for the first [`LIMIT`] calls of this kind, and say so when it stops.
pub fn note(kind: &str, detail: &str) {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    if std::env::var_os("ANYANDROID_TRACE_CALL_ARGS").is_none() {
        return;
    }
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    if n < LIMIT {
        eprintln!("call args: {kind} {detail}");
        if n + 1 == LIMIT {
            eprintln!(
                "call args: {LIMIT} call(s) printed and this trace stops here, so the log stays readable and the trace does not become the thing that changes the stack"
            );
        }
    }
}
