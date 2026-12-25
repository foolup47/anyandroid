//! The `JavaVM` interface a loaded object gets from `JNI_OnLoad`, and what it answers today: nothing, by name.
//!
//! A `JavaVM *` has the same shape as a `JNIEnv *` - a pointer to a word that points at a function table - and the
//! table is `struct JNIInvokeInterface` in `fixtures/jni/jni.h`: 8 entries, indices 0 to 7, three reserved words and
//! then `DestroyJavaVM` (3), `AttachCurrentThread` (4), `DetachCurrentThread` (5), `GetEnv` (6) and
//! `AttachCurrentThreadAsDaemon` (7).
//!
//! **Every entry is a refusal today, and that is the decision rather than a stop on the way to one.** Attaching a
//! thread means three things this tree does not have: an environment per thread, a way to find that environment from
//! the thread, and a rule for what happens when a guest thread that our loader started reaches `AttachCurrentThread`
//! through the guest's own pthread shim. Each of them is answerable, and a guessed answer to any of them is a
//! plausible wrong value rather than a missing feature: a native that gets a `JNIEnv *` from an attach that did not
//! really attach calls through a table into an environment that is not its own, and the crash lands in the guest
//! (docs/DECISIONS.md entry 371).
//!
//! What the attach path has to reckon with, and why the table is cut on its own before any of it is written: our
//! loader gives every thread it starts a `PT_TLS` block and points the thread pointer at it with `WRFSBASE`, measured
//! on Windows CI on the main thread and three worker threads (the M6 gate record). So a thread that reaches this
//! table has an `%fs` base that is ours, not the platform's - which is exactly where a per-thread environment could
//! live, and exactly why putting one there is a decision and not a detail: the block's layout is the guest's TLS
//! image, not ours, and anything we add to it changes what the guest sees at `%fs:`.
//!
//! The refusals are generated from the header (`scripts/jni-table.py --emit-vm`) so a native is told which entry it
//! called, the same rule the environment table follows.

use core::ffi::c_void;

#[path = "jnivm_refusals.rs"]
mod jnivm_refusals;

/// The number of entries in the JavaVM interface table, from the header: indices 0 to 7.
pub const ENTRIES: usize = jnivm_refusals::ENTRIES;

/// The `JavaVM` one loaded object is given: a word holding the table's address, so `&vm` is the `JavaVM *` the
/// specification describes.
#[repr(C)]
pub struct JavaVm {
    /// First field on purpose: this is the word a `JavaVM *` points at.
    functions: *const usize,
    /// The heap a thread that attaches reaches. A `JNIEnv` belongs to a thread, and a thread that attaches gets a new
    /// environment; without this the environment would have no heap and could not resolve a class. The heap belongs to
    /// the VM, because the VM is what the guest holds across threads (docs/DECISIONS.md entry 792).
    heap: Option<std::sync::Arc<std::sync::Mutex<Box<dyn crate::jnienv::Objects + Send>>>>,
}

impl Default for JavaVm {
    fn default() -> Self {
        JavaVm::new()
    }
}

impl JavaVm {
    pub fn new() -> JavaVm {
        JavaVm {
            functions: table().as_ptr(),
            heap: None,
        }
    }

    /// A VM whose attached threads reach this heap, so a native thread the guest creates can call back into Java.
    pub fn with_heap(
        heap: std::sync::Arc<std::sync::Mutex<Box<dyn crate::jnienv::Objects + Send>>>,
    ) -> JavaVm {
        JavaVm {
            functions: table().as_ptr(),
            heap: Some(heap),
        }
    }

    /// The `JavaVM *` to hand a loaded object. The caller must not move the value while the object holds it.
    pub fn as_java_vm(&mut self) -> *mut c_void {
        self as *mut JavaVm as *mut c_void
    }
}

/// `jint JNI_OK`: success.
pub const JNI_OK: i32 = 0;
/// `jint JNI_EDETACHED`: the thread is not attached to the VM.
pub const JNI_EDETACHED: i32 = -2;
/// The interface version `GetEnv` reports when it answers one: JNI 1.6.
pub const JNI_VERSION_1_6: i32 = 0x0001_0006;

/// `jint AttachCurrentThread(JavaVM *vm, JNIEnv **penv, void *args)`: attach the calling thread and answer its
/// environment. The record lives in the platform's thread-local storage, never in the guest's `%fs` image
/// (docs/DECISIONS.md entry 372).
unsafe extern "C" fn attach_current_thread(
    vm: *mut c_void,
    penv: *mut *mut c_void,
    _args: *mut c_void,
) -> i32 {
    if penv.is_null() {
        return -1;
    }
    // The environment this thread gets reaches the VM's heap when the VM has one, so a thread the guest created can make
    // the same calls the loading thread makes (docs/DECISIONS.md entry 792).
    let heap = if vm.is_null() {
        None
    } else {
        unsafe { &*(vm as *const JavaVm) }.heap.clone()
    };
    let env = match heap {
        Some(heap) => crate::threads::attach_with(Box::new(crate::jnienv::SharedHeap::new(heap))),
        None => crate::threads::attach(),
    };
    unsafe { *penv = env };
    JNI_OK
}

/// `jint DetachCurrentThread(JavaVM *vm)`: free the calling thread's environment. Not attached is not an error.
unsafe extern "C" fn detach_current_thread(_vm: *mut c_void) -> i32 {
    crate::threads::detach();
    JNI_OK
}

/// `jint GetEnv(JavaVM *vm, void **penv, jint version)`: the calling thread's environment if it is attached, and
/// `JNI_EDETACHED` with a null answer if it is not. It never attaches: the specification says so.
unsafe extern "C" fn get_env(_vm: *mut c_void, penv: *mut *mut c_void, version: i32) -> i32 {
    if penv.is_null() {
        return -1;
    }
    if version != JNI_VERSION_1_6 {
        // JNI_EVERSION: the interface version this environment does not speak.
        unsafe { *penv = std::ptr::null_mut() };
        return -3;
    }
    match crate::threads::current() {
        Some(env) => {
            unsafe { *penv = env };
            JNI_OK
        }
        None => {
            unsafe { *penv = std::ptr::null_mut() };
            JNI_EDETACHED
        }
    }
}

/// The function table, built once: the generated refusals, with the three thread entries replaced.
fn table() -> &'static [usize] {
    static TABLE: std::sync::OnceLock<[usize; ENTRIES]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0usize; ENTRIES];
        for (index, entry) in t.iter_mut().enumerate() {
            *entry = jnivm_refusals::REFUSALS[index] as usize;
        }
        t[4] = attach_current_thread as *const () as usize;
        t[5] = detach_current_thread as *const () as usize;
        t[6] = get_env as *const () as usize;
        t
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is the header's length, the three thread entries answer, and every other entry is the refusal
    /// generated for its index.
    #[test]
    fn the_java_vm_table_is_the_headers_length_and_answers_three_entries() {
        let table = table();
        assert_eq!(
            table.len(),
            8,
            "the header's JNIInvokeInterface has 8 entries"
        );
        for index in [4usize, 5, 6] {
            assert_ne!(
                table[index],
                jnivm_refusals::REFUSALS[index] as usize,
                "entry {index} answers"
            );
        }
        for index in [0usize, 1, 2, 3, 7] {
            assert_eq!(
                table[index],
                jnivm_refusals::REFUSALS[index] as usize,
                "entry {index} is the refusal generated for it"
            );
        }
    }
}
