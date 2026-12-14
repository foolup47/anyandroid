//! What a native sees when an exception is pending, measured from the native's side.
//!
//! The specification (design chapter, "Exception Handling") says a native must clear a pending exception before
//! making other JNI calls, and names the entries that are safe while one is pending. The commonest pattern in real
//! native code is exactly one of them - check, delete the local reference, return - so a `DeleteLocalRef` that refused
//! while pending would break ordinary code. These three shapes are what has to hold (docs/DECISIONS.md entry 369):
//!
//! * `pattern`: `ExceptionCheck` answers 1, `DeleteLocalRef` runs, `ExceptionClear` clears, `ExceptionCheck` answers 0,
//!   and the child exits 0. The check, delete, return pattern completing is the whole point of the safe set.
//! * `unsafe`: an entry the specification does not list - `GetVersion`, index 4 - stops the native with a message
//!   that names both the entry and the pending exception reference.
//! * `survives`: an exception raised inside a pushed frame is still pending after the frame pops, because the pending
//!   slot belongs to the environment and not to the frame.

use anyandroid_native::jnienv::Env;
use core::ffi::c_void;

/// Set in the child, with the shape's name, so the same test binary runs the probe instead of spawning one.
const PROBE: &str = "AA_JNI_PENDING_PROBE";

const GET_VERSION: usize = 4;
const PUSH_LOCAL_FRAME: usize = 19;
const POP_LOCAL_FRAME: usize = 20;
const DELETE_LOCAL_REF: usize = 23;
const EXCEPTION_CLEAR: usize = 17;
const EXCEPTION_CHECK: usize = 228;

type Check = unsafe extern "C" fn(*mut c_void) -> u8;
type Clear = unsafe extern "C" fn(*mut c_void);
type Delete = unsafe extern "C" fn(*mut c_void, *mut c_void);
type Push = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type Pop = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type Version = unsafe extern "C" fn(*mut c_void) -> i32;

unsafe fn entry<T: Copy>(env: *mut c_void, index: usize) -> T {
    let table = unsafe { *(env as *const usize) as *const usize };
    let word = unsafe { *table.add(index) };
    assert_ne!(word, 0, "entry {index} is a null pointer");
    unsafe { std::mem::transmute_copy::<usize, T>(&word) }
}

fn pattern() {
    let mut env = Env::new();
    let throwable = env.reference(0x5678).expect("a reference");
    env.raise(throwable);
    let jni = env.as_jni_env();
    unsafe {
        let check: Check = entry(jni, EXCEPTION_CHECK);
        let delete: Delete = entry(jni, DELETE_LOCAL_REF);
        let clear: Clear = entry(jni, EXCEPTION_CLEAR);
        assert_eq!(check(jni), 1, "an exception is pending");
        delete(jni, throwable as *mut c_void);
        clear(jni);
        assert_eq!(check(jni), 0, "the clear cleared it");
    }
    println!("pending: check, delete and return completed with an exception pending");
}

fn unsafe_entry() -> ! {
    let mut env = Env::new();
    let throwable = env.reference(0x5678).expect("a reference");
    env.raise(throwable);
    let jni = env.as_jni_env();
    unsafe {
        let version: Version = entry(jni, GET_VERSION);
        version(jni);
    }
    println!("pending: an unsafe entry ran with an exception pending");
    std::process::exit(0);
}

fn survives() {
    let mut env = Env::new();
    let throwable = env.reference(0x5678).expect("a reference");
    let jni = env.as_jni_env();
    unsafe {
        let push: Push = entry(jni, PUSH_LOCAL_FRAME);
        let pop: Pop = entry(jni, POP_LOCAL_FRAME);
        let check: Check = entry(jni, EXCEPTION_CHECK);
        assert_eq!(push(jni, 4), 0, "the frame opened");
        env.raise(throwable);
        assert_eq!(
            pop(jni, std::ptr::null_mut()) as usize,
            0,
            "the frame popped"
        );
        assert_eq!(
            check(jni),
            1,
            "the exception is still pending after the pop"
        );
    }
    println!("pending: an exception raised inside a frame is still pending after the pop");
}

fn run(shape: &str) -> std::process::Output {
    let exe = std::env::current_exe().expect("the test binary's path");
    std::process::Command::new(exe)
        .args([
            "the_native_sees_the_pending_exception_rules",
            "--exact",
            "--nocapture",
        ])
        .env(PROBE, shape)
        .output()
        .expect("the probe child")
}

#[test]
fn the_native_sees_the_pending_exception_rules() {
    if let Some(shape) = std::env::var_os(PROBE) {
        match shape.to_string_lossy().as_ref() {
            "pattern" => {
                pattern();
                std::process::exit(0);
            }
            "unsafe" => unsafe_entry(),
            "survives" => {
                survives();
                std::process::exit(0);
            }
            other => panic!("unknown shape {other}"),
        }
    }

    let out = run("pattern");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "check, delete and return has to complete with an exception pending; the native saw:\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("pending: check, delete and return completed with an exception pending"),
        "the pattern has to complete; the native saw:\n{stdout}"
    );

    let out = run("unsafe");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "an entry outside the safe set has to stop the native; it exited {:?} and printed:\n{stdout}{stderr}",
        out.status
    );
    assert!(
        stderr.contains("JNI entry 4 (GetVersion)") && stderr.contains("pending"),
        "the refusal has to name the entry and the pending exception; the native saw:\n{stderr}"
    );

    let out = run("survives");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "a pending exception survives a frame pop; the native saw:\n{stdout}{stderr}"
    );
    assert!(
        stdout
            .contains("pending: an exception raised inside a frame is still pending after the pop"),
        "the pending slot belongs to the environment, not the frame; the native saw:\n{stdout}"
    );
}
