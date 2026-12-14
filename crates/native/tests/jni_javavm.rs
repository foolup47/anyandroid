//! What a native sees when it reaches the JavaVM table, measured from the native's side.
//!
//! Two entries of `struct JNIInvokeInterface` are still refusals here - `DestroyJavaVM` and
//! `AttachCurrentThreadAsDaemon` - and the refusal names the entry by index and by the header's name, so a native that
//! called one is told which (docs/DECISIONS.md entries 371 and 372). `AttachCurrentThread`, `DetachCurrentThread` and
//! `GetEnv` answer now and are measured in `jni_attach.rs`. One child per refusing entry, each calling through the
//! table the `JavaVM *` points at.

use anyandroid_native::javavm::JavaVm;
use core::ffi::c_void;

/// Set in the child, with the entry's index, so the same test binary runs the probe instead of spawning one.
const PROBE: &str = "AA_JNI_VM_PROBE";

/// The JavaVM entries this tree still refuses, by the header's index: `DestroyJavaVM` (no VM to destroy) and
/// `AttachCurrentThreadAsDaemon` (a daemon attachment is a lifetime rule this tree has not decided).
const ENTRIES: [(usize, &str); 2] = [(3, "DestroyJavaVM"), (7, "AttachCurrentThreadAsDaemon")];

fn probe(index: usize) -> ! {
    let mut vm = JavaVm::new();
    let java_vm = vm.as_java_vm();
    unsafe {
        let table = *(java_vm as *const usize) as *const usize;
        let word = *table.add(index);
        assert_ne!(word, 0, "entry {index} is a null pointer");
        let entry: unsafe extern "C" fn(*mut c_void) -> ! =
            std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void) -> !>(word);
        entry(java_vm);
    }
}

#[test]
fn a_native_that_reaches_the_java_vm_is_told_which_entry_it_called() {
    if let Some(index) = std::env::var_os(PROBE) {
        probe(index.to_string_lossy().parse().expect("an index"));
    }
    let exe = std::env::current_exe().expect("the test binary's path");
    for (index, name) in ENTRIES {
        let out = std::process::Command::new(&exe)
            .args([
                "a_native_that_reaches_the_java_vm_is_told_which_entry_it_called",
                "--exact",
                "--nocapture",
            ])
            .env(PROBE, index.to_string())
            .output()
            .expect("the probe child");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success(),
            "entry {index} ({name}) has to stop the native rather than answer; it exited {:?} and the native saw:\n{stderr}",
            out.status
        );
        assert!(
            stderr.contains(&format!("JavaVM entry {index} ({name})")),
            "the refusal has to name JavaVM entry {index} ({name}); the native saw:\n{stderr}"
        );
    }
}
