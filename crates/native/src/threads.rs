//! The environment a thread gets when it attaches, and where that environment lives.
//!
//! A `JNIEnv` belongs to a thread: `AttachCurrentThread` answers one for the calling thread, `DetachCurrentThread`
//! frees it, and two threads never share one. This module is that per-thread record.
//!
//! **Where it lives, and where it must not.** Not in the guest's `%fs` block. Our loader gives every thread it starts a
//! `PT_TLS` image and points the thread pointer at it with `WRFSBASE`; that block is the guest's, and anything added to
//! it changes what the guest reads at offsets it computes for itself. The platform's `%gs` is untouched by our loader -
//! the gate's own measurement separated the three bases and found `%gs` still pointing at the TEB - and guest threads
//! are real OS threads, so they have an ordinary TEB and ordinary platform TLS. So the record lives in the platform's
//! thread-local storage, keyed by the OS thread, and the guest's `%fs` image is left exactly as the guest built it
//! (docs/DECISIONS.md entry 372).
//!
//! **What this does not do.** Nothing reclaims a record from a thread that attaches and never detaches. It is freed by
//! `detach`, and a thread that exits without detaching leaves one boxed environment behind - the platform's thread-local
//! destructors run on a normal thread exit, so the box is freed then, and a thread that is killed outright leaks it.
//! There is no cap and no registry: nothing enumerates attached threads, so nothing can reclaim them.
//!
//! The environment is boxed so its address is stable: `JNIEnv *` is a pointer into it, and a native may hold it for as
//! long as it is attached.

use crate::jnienv::Env;
use core::cell::RefCell;
use core::ffi::c_void;

thread_local! {
    /// The environment this thread attached with, if it did. Boxed so the address a `JNIEnv *` carries does not move.
    static ENV: RefCell<Option<Box<Env>>> = const { RefCell::new(None) };
}

/// Attach the calling thread, or answer the environment it already has. The pointer is a `JNIEnv *` and stays valid
/// until the same thread calls [`detach`].
pub fn attach() -> *mut c_void {
    ENV.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(Box::new(Env::new()));
        }
        let env = slot.as_mut().expect("just attached");
        env.as_jni_env()
    })
}

/// Attach the calling thread with an object heap behind its environment. This is how a loader attaches the thread that
/// is about to enter `JNI_OnLoad`: the environment that thread's `GetEnv` answers has to be the same one the object
/// will make its calls through, heap included (docs/DECISIONS.md entry 385).
pub fn attach_with(heap: Box<dyn crate::jnienv::Objects>) -> *mut c_void {
    ENV.with(|slot| {
        let mut slot = slot.borrow_mut();
        *slot = Some(Box::new(Env::with_objects(heap)));
        let env = slot.as_mut().expect("just attached");
        env.as_jni_env()
    })
}

/// Whether the calling thread is attached.
pub fn attached() -> bool {
    ENV.with(|slot| slot.borrow().is_some())
}

/// Detach the calling thread: free its environment. Detaching a thread that is not attached is not an error, which is
/// what the specification says of `DetachCurrentThread`.
pub fn detach() {
    ENV.with(|slot| {
        *slot.borrow_mut() = None;
    });
}

/// Run `f` with the environment this thread attached with, for a caller that has to read through it the way a native
/// does. `None` when the thread is not attached, and nothing runs then (docs/DECISIONS.md entry 392).
pub fn with_env<R>(f: impl FnOnce(&mut Env) -> R) -> Option<R> {
    ENV.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.as_mut().map(|env| f(env))
    })
}

/// The address of the environment this thread attached with, without attaching it. For a test or a diagnostic that
/// wants to compare two threads' environments.
pub fn current() -> Option<*mut c_void> {
    ENV.with(|slot| slot.borrow_mut().as_mut().map(|env| env.as_jni_env()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_env_runs_with_this_threads_environment_and_nothing_when_it_has_none() {
        detach();
        assert!(
            with_env(|_| ()).is_none(),
            "a thread that is not attached has no environment"
        );
        let pointer = attach();
        assert!(!pointer.is_null());
        let address = with_env(|env| env.as_jni_env()).expect("an environment");
        assert_eq!(
            address, pointer,
            "the environment with_env hands out is the one this thread attached with"
        );
        detach();
        assert!(with_env(|_| ()).is_none());
    }
}
