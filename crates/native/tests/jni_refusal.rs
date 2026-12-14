//! What a native sees when it calls a JNI environment entry this tree does not answer.
//!
//! The complaint this test exists for: the refusal was one function for every unimplemented index and its message
//! named no index, so a native that called `ExceptionCheck` was told the table refuses "every other entry" and could
//! not tell which call it had made (docs/DECISIONS.md entry 365). The measurement is the guest's side: the child
//! process here is the native, it calls index 228 through the environment's own table, and the parent reads the
//! child's stderr, which is all a native's caller would ever see.

use anyandroid_native::jnienv::Env;
use core::ffi::c_void;

/// Set in the child, so the same test binary runs the probe instead of spawning one.
const PROBE: &str = "AA_JNI_REFUSAL_PROBE";

/// Index 31 of the JNI native interface table: `GetObjectClass`, from `fixtures/jni/jni.h`. It was 228 until
/// `ExceptionCheck` started answering (entry 369) and 6 until `FindClass` did (entry 379); this test needs an entry
/// that still refuses.
const GET_OBJECT_CLASS: usize = 31;

fn probe() -> ! {
    let mut env = Env::new();
    let jni_env = env.as_jni_env();
    unsafe {
        // `JNIEnv *` is a pointer to the word holding the table's address, and a native calls an entry through it.
        let table = *(jni_env as *const usize) as *const usize;
        let entry: unsafe extern "C" fn(*mut c_void) -> ! = std::mem::transmute::<
            usize,
            unsafe extern "C" fn(*mut c_void) -> !,
        >(*table.add(GET_OBJECT_CLASS));
        entry(jni_env);
    }
}

#[test]
fn a_native_that_calls_a_refused_entry_is_told_which_one() {
    if std::env::var_os(PROBE).is_some() {
        probe();
    }
    let exe = std::env::current_exe().expect("the test binary's path");
    let out = std::process::Command::new(exe)
        .args([
            "a_native_that_calls_a_refused_entry_is_told_which_one",
            "--exact",
            "--nocapture",
        ])
        .env(PROBE, "1")
        .output()
        .expect("the probe child");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "the child has to stop, and it exited {:?}",
        out.status
    );
    assert!(
        stderr.contains("31"),
        "the refusal has to name the index the native called; the native saw:\n{stderr}"
    );
    assert!(
        stderr.contains("GetObjectClass"),
        "the refusal has to name the call; the native saw:\n{stderr}"
    );
}
