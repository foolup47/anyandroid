//! The C++ ABI's atexit list, owned by the loader (docs/DECISIONS.md entry 95).
//!
//! Three names, and the list behind them is this module's own rather than the host's. Forwarding to the
//! host would put the object's handlers on the host's list, which runs at the host's exit with the host's
//! dso handle, and the MSVC CRT exports neither `__cxa_atexit` nor `__cxa_finalize` at all.
//!
//! The semantics are the Itanium C++ ABI's, section 3.3.6.3 ("Runtime API"), which says of
//! `__cxa_atexit(f, p, d)`: "This registration ... is intended to cause the call f(p) when DSO d is
//! unloaded, before all such termination calls registered before this one. It returns zero if registration
//! is successful, nonzero on failure." Of `__cxa_finalize(d)`: "When __cxa_finalize(d) is called, it should
//! walk the termination function list, calling each in turn if d matches __dso_handle for the termination
//! function entry. If d == NULL, it should call all of them." And on order and repetition: "the destructors
//! must be called by __cxa_finalize() in the opposite of the order in which they were enqueued by
//! __cxa_atexit", and "Multiple calls to __cxa_finalize shall not result in calling termination function
//! entries multiple times; the implementation may either remove entries or mark them finished." The same
//! section has the linker define a hidden `__dso_handle` and put `__cxa_finalize(&__dso_handle)` first in
//! the FINI list, which is why the loader reads that symbol and runs this list before `fini_array`.
//!
//! `__cxa_thread_atexit_impl` is not in the ABI text at all: it is glibc's name for the thread-local
//! variant, and its "the handler runs when the calling thread exits" is glibc's semantics rather than the
//! specification's. This module registers it per thread and runs it only from `run_thread_locals`, which is
//! where the loader's limits show: nothing calls it at thread exit.
//!
//! What this module does itself and what it cannot: the registration, the reverse order and the dso
//! scoping are all here. The thread-local list is kept per thread, but nothing runs it at thread exit,
//! because a thread's exit is not something this loader is told about; `run_thread_locals` is the entry
//! point that would run them, and the probe calls it to show the order. That limit is stated in the entry
//! rather than papered over with a handler that runs at the wrong time.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use super::{Entry, ATEXIT};

/// A handler as the ABI declares it: one argument, no return value, the object's own convention.
pub type Handler = unsafe extern "sysv64" fn(*mut c_void);

/// One registration: the handler, its argument, the dso it belongs to and, for the thread-local variant,
/// the thread that registered it.
struct Registration {
    handler: Handler,
    arg: *mut c_void,
    dso: *mut c_void,
    thread: Option<u64>,
}

/// The pointers in a registration are the object's own code and data, handed to the shim under the ABI, and
/// the list is reached through a mutex, so a registration can cross threads.
unsafe impl Send for Registration {}

/// The list is shared by every object in this process, which is what a dso handle is for.
static LIST: Mutex<Vec<Registration>> = Mutex::new(Vec::new());
static NEXT_THREAD: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// This thread's number, handed out once. The thread-local registrations are keyed by it.
    static THREAD: u64 = NEXT_THREAD.fetch_add(1, Ordering::Relaxed);
}

fn current_thread() -> u64 {
    THREAD.with(|t| *t)
}

fn register(handler: Handler, arg: *mut c_void, dso: *mut c_void, thread: Option<u64>) {
    let mut list = LIST.lock().expect("the atexit list");
    list.push(Registration {
        handler,
        arg,
        dso,
        thread,
    });
}

/// `int __cxa_atexit(void (*)(void *), void *, void *)`: register a handler for this dso.
///
/// # Safety
/// The handler and the argument are the object's: the shim stores them and calls the handler with that
/// argument later, so both have to stay valid for as long as the registration lives.
pub unsafe extern "sysv64" fn __cxa_atexit(
    handler: Handler,
    arg: *mut c_void,
    dso: *mut c_void,
) -> i32 {
    register(handler, arg, dso, None);
    0
}

/// `int __cxa_thread_atexit_impl(void (*)(void *), void *, void *)`: register a handler for this thread.
///
/// # Safety
/// The same contract as `__cxa_atexit`: the handler and its argument have to stay valid until they run.
pub unsafe extern "sysv64" fn __cxa_thread_atexit_impl(
    handler: Handler,
    arg: *mut c_void,
    dso: *mut c_void,
) -> i32 {
    register(handler, arg, dso, Some(current_thread()));
    0
}

/// `void __cxa_finalize(void *)`: run the handlers for that dso, in reverse registration order, and with a
/// null dso every registered handler. Thread-local registrations are not run here: their thread has not
/// exited.
///
/// # Safety
/// The handlers run, and they are the object's own code: whatever they do happens inside this call.
pub unsafe extern "sysv64" fn __cxa_finalize(dso: *mut c_void) {
    let mut run: Vec<Registration> = Vec::new();
    {
        let mut list = LIST.lock().expect("the atexit list");
        let mut keep: Vec<Registration> = Vec::with_capacity(list.len());
        for r in list.drain(..) {
            let mine = r.thread.is_none() && (dso.is_null() || r.dso == dso);
            if mine {
                run.push(r);
            } else {
                keep.push(r);
            }
        }
        *list = keep;
    }
    for r in run.iter().rev() {
        unsafe { (r.handler)(r.arg) };
    }
}

/// Run this thread's thread-local handlers, in reverse registration order. Nothing calls this at thread
/// exit: the loader is not told when a thread exits, and the entry says so. It is here so the order can be
/// measured rather than described.
pub fn run_thread_locals() {
    let me = current_thread();
    let mut run: Vec<Registration> = Vec::new();
    {
        let mut list = LIST.lock().expect("the atexit list");
        let mut keep: Vec<Registration> = Vec::with_capacity(list.len());
        for r in list.drain(..) {
            if r.thread == Some(me) {
                run.push(r);
            } else {
                keep.push(r);
            }
        }
        *list = keep;
    }
    for r in run.iter().rev() {
        unsafe { (r.handler)(r.arg) };
    }
}

/// Run one dso's handlers, for the loader's own unload path.
///
/// # Safety
/// The handle has to be a dso handle the object registered with, and the handlers it selects are the
/// object's own code.
pub unsafe fn finalize(dso: *mut c_void) {
    __cxa_finalize(dso)
}

/// How many registrations are still waiting, so a row can print it rather than assume it.
pub fn pending() -> usize {
    LIST.lock().expect("the atexit list").len()
}

/// The three names, in the table's shape.
pub fn entries() -> Vec<Entry> {
    vec![
        Entry {
            name: "__cxa_atexit",
            addr: __cxa_atexit as *const () as usize,
            shape: ATEXIT,
        },
        Entry {
            name: "__cxa_finalize",
            addr: __cxa_finalize as *const () as usize,
            shape: ATEXIT,
        },
        Entry {
            name: "__cxa_thread_atexit_impl",
            addr: __cxa_thread_atexit_impl as *const () as usize,
            shape: ATEXIT,
        },
    ]
}
