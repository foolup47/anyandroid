//! What a native sees when it reaches the JavaVM table, measured from the native's side.
//!
//! Every entry of `struct JNIInvokeInterface` is a refusal here (docs/DECISIONS.md entry 371), and the refusal names
//! the entry by index and by the header's name, so a native that called `AttachCurrentThread` is told that and not
//! that "the table" refused it. One child per entry, each calling through the table the `JavaVM *` points at.

use anyandroid_native::javavm::JavaVm;
use core::ffi::c_void;

/// Set in the child, with the entry's index, so the same test binary runs the probe instead of spawning one.
const PROBE: &str = "AA_JNI_VM_PROBE";

/// The JavaVM entries this tree refuses, by the header's index. `AttachCurrentThreadAsDaemon` is here too: it is the
/// same absence as `AttachCurrentThread`, and a native that calls it deserves the same named refusal.
const ENTRIES: [(usize, &str); 5] = [
    (3, "DestroyJavaVM"),
    (4, "AttachCurrentThread"),
    (5, "DetachCurrentThread"),
    (6, "GetEnv"),
    (7, "AttachCurrentThreadAsDaemon"),
];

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
