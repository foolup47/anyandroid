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
        }
    }

    /// The `JavaVM *` to hand a loaded object. The caller must not move the value while the object holds it.
    pub fn as_java_vm(&mut self) -> *mut c_void {
        self as *mut JavaVm as *mut c_void
    }
}

/// The function table, built once, every entry a refusal generated from the header.
fn table() -> &'static [usize] {
    static TABLE: std::sync::OnceLock<[usize; ENTRIES]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0usize; ENTRIES];
        for (index, entry) in t.iter_mut().enumerate() {
            *entry = jnivm_refusals::REFUSALS[index] as usize;
        }
        t
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is the header's length and every entry is the refusal generated for that index.
    #[test]
    fn the_java_vm_table_is_the_headers_length_and_refuses_every_entry() {
        let table = table();
        assert_eq!(
            table.len(),
            8,
            "the header's JNIInvokeInterface has 8 entries"
        );
        for (index, entry) in table.iter().enumerate() {
            assert_eq!(
                *entry,
                jnivm_refusals::REFUSALS[index] as usize,
                "entry {index} is the refusal generated for it"
            );
        }
    }
}
