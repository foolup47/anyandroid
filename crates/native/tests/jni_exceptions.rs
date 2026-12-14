//! What a native sees when it reaches for an exception in this environment.
//!
//! One of the six exception entries still answers nothing: `ExceptionDescribe` is a refusal, and the refusal names the
//! entry it was asked for (docs/DECISIONS.md entries 368 and 369). This file measures that from the native's side, one
//! child per entry. `ExceptionOccurred`, `ExceptionClear` and `ExceptionCheck` answer and are measured in
//! `jni_pending.rs`; `Throw` and `ThrowNew` answer now and are measured from a guest's side by
//! `scripts/row-jni-guest-fixture.sh`, which raises through `ThrowNew` and reads the pending exception back
//! (docs/DECISIONS.md entry 397).
//!
//! The indices and names are the pinned header's (`fixtures/jni/jni.h`), which is also where the refusal table's
//! names come from, so this test and the generated table cannot disagree about which index is which call.

use anyandroid_native::jnienv::Env;
use core::ffi::c_void;

/// Set in the child, with the entry's index, so the same test binary runs the probe instead of spawning one.
const PROBE: &str = "AA_JNI_EXCEPTION_PROBE";

/// The exception entries, by the header's index: `Throw`, `ThrowNew`, `ExceptionOccurred`, `ExceptionDescribe`,
/// `ExceptionClear`, and `ExceptionCheck` last in the table.
const ENTRIES: [(usize, &str); 1] = [(16, "ExceptionDescribe")];

fn probe(index: usize) -> ! {
    let mut env = Env::new();
    let jni_env = env.as_jni_env();
    unsafe {
        let table = *(jni_env as *const usize) as *const usize;
        let word = *table.add(index);
        assert_ne!(word, 0, "entry {index} is a null pointer");
        let entry: unsafe extern "C" fn(*mut c_void) -> ! =
            std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void) -> !>(word);
        entry(jni_env);
    }
}

#[test]
fn a_native_that_reaches_for_an_exception_is_told_which_entry_it_called() {
    if let Some(index) = std::env::var_os(PROBE) {
        probe(index.to_string_lossy().parse().expect("an index"));
    }
    let exe = std::env::current_exe().expect("the test binary's path");
    for (index, name) in ENTRIES {
        let out = std::process::Command::new(&exe)
            .args([
                "a_native_that_reaches_for_an_exception_is_told_which_entry_it_called",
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
            stderr.contains(&format!("JNI entry {index} ({name})")),
            "the refusal has to name entry {index} ({name}); the native saw:\n{stderr}"
        );
    }
}
