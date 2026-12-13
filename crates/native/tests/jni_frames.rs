//! What a native sees at a local reference frame's edges.
//!
//! The frame semantics themselves are the table's, tested in `jnienv` and `jnienv::refs`. This file measures the
//! native's view of them, because that is the side a wrong answer crashes: each scenario runs the test binary as a
//! child, the child calls the JNI environment entries through the table the environment handed it, and the parent
//! reads the child's exit status and its stderr - all a native's caller would ever see (docs/DECISIONS.md entry 367).
//!
//! Three scenarios, one per thing a native can do wrong with a frame:
//!
//! * `use-after-pop`: a reference the frame issued, used after the frame popped. It has to be refused by name, not
//!   answered with whatever took its slot.
//! * `stale-handle`: a reference deleted inside its own frame, then used after the slot was handed out again. The
//!   old handle has to be refused rather than naming the new reference.
//! * `carried`: a reference carried out of a frame by `PopLocalFrame`. It has to be live in the frame below and name
//!   the same object, which is the one case where a reference outlives the frame that issued it.

use anyandroid_native::jnienv::Env;
use core::ffi::c_void;

/// Set in the child, with the scenario's name, so the same test binary runs the probe instead of spawning one.
const PROBE: &str = "AA_JNI_FRAME_PROBE";

/// The JNI native interface table's indices, from `fixtures/jni/jni.h`.
const PUSH_LOCAL_FRAME: usize = 19;
const POP_LOCAL_FRAME: usize = 20;
const DELETE_LOCAL_REF: usize = 23;
const IS_SAME_OBJECT: usize = 24;
const NEW_LOCAL_REF: usize = 25;

type Push = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type Pop = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type Delete = unsafe extern "C" fn(*mut c_void, *mut c_void);
type Same = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> u8;
type New = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;

/// The entry at `index` in the table the environment handed out, as a native reaches it: `JNIEnv *` is a pointer
/// to the word holding the table's address, and the entry is that table's `index`th word.
unsafe fn entry<T: Copy>(env: *mut c_void, index: usize) -> T {
    let table = unsafe { *(env as *const usize) as *const usize };
    let word = unsafe { *table.add(index) };
    assert_ne!(word, 0, "entry {index} is a null pointer");
    unsafe { std::mem::transmute_copy::<usize, T>(&word) }
}

fn use_after_pop() -> ! {
    let mut env = Env::new();
    let first = env.reference(0x1234).expect("a reference") as *mut c_void;
    let jni = env.as_jni_env();
    unsafe {
        let push: Push = entry(jni, PUSH_LOCAL_FRAME);
        let new: New = entry(jni, NEW_LOCAL_REF);
        let pop: Pop = entry(jni, POP_LOCAL_FRAME);
        let delete: Delete = entry(jni, DELETE_LOCAL_REF);
        assert_eq!(push(jni, 4), 0, "the frame opened");
        let inner = new(jni, first);
        assert!(!inner.is_null(), "the frame issued a reference");
        assert!(
            pop(jni, std::ptr::null_mut()).is_null(),
            "the pop carried nothing out"
        );
        // The frame is gone. A native that kept the reference and uses it now gets whatever this environment says.
        delete(jni, inner);
    }
    println!("frames: the reference survived the pop");
    std::process::exit(0);
}

fn stale_handle() -> ! {
    let mut env = Env::new();
    let first = env.reference(0x1234).expect("a reference") as *mut c_void;
    let jni = env.as_jni_env();
    unsafe {
        let push: Push = entry(jni, PUSH_LOCAL_FRAME);
        let new: New = entry(jni, NEW_LOCAL_REF);
        let delete: Delete = entry(jni, DELETE_LOCAL_REF);
        assert_eq!(push(jni, 4), 0, "the frame opened");
        let old = new(jni, first);
        assert!(!old.is_null(), "the frame issued a reference");
        delete(jni, old);
        let reused = new(jni, first);
        assert!(!reused.is_null(), "the slot was handed out again");
        assert_ne!(old, reused, "the second reference is not the first");
        // The old handle's slot now holds another reference: the answer has to be a refusal, not `reused`.
        delete(jni, old);
    }
    println!("frames: the stale handle was answered");
    std::process::exit(0);
}

fn carried() {
    let mut env = Env::new();
    let first = env.reference(0x1234).expect("a reference") as *mut c_void;
    let jni = env.as_jni_env();
    unsafe {
        let push: Push = entry(jni, PUSH_LOCAL_FRAME);
        let new: New = entry(jni, NEW_LOCAL_REF);
        let pop: Pop = entry(jni, POP_LOCAL_FRAME);
        let same: Same = entry(jni, IS_SAME_OBJECT);
        assert_eq!(push(jni, 4), 0, "the frame opened");
        let inner = new(jni, first);
        assert!(!inner.is_null(), "the frame issued a reference");
        let out = pop(jni, inner);
        assert!(!out.is_null(), "the pop carried the reference out");
        assert_eq!(
            same(jni, first, out),
            1,
            "the carried reference names the same object"
        );
    }
    println!("frames: the carried reference is live and names the object it was made from");
}

fn run(scenario: &str) -> std::process::Output {
    let exe = std::env::current_exe().expect("the test binary's path");
    std::process::Command::new(exe)
        .args([
            "the_native_sees_the_frame_rules_through_the_table",
            "--exact",
            "--nocapture",
        ])
        .env(PROBE, scenario)
        .output()
        .expect("the probe child")
}

fn child_output(out: &std::process::Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn the_native_sees_the_frame_rules_through_the_table() {
    if let Some(scenario) = std::env::var_os(PROBE) {
        match scenario.to_string_lossy().as_ref() {
            "use-after-pop" => use_after_pop(),
            "stale-handle" => stale_handle(),
            "carried" => {
                carried();
                std::process::exit(0);
            }
            other => panic!("unknown scenario {other}"),
        }
    }

    let out = run("use-after-pop");
    let (stdout, stderr) = child_output(&out);
    assert!(
        !out.status.success(),
        "a reference from a popped frame has to stop the native; it exited {:?} and printed:\n{stdout}{stderr}",
        out.status
    );
    assert!(
        stderr.contains("jni: reference"),
        "the refusal has to name the reference the native used; the native saw:\n{stderr}"
    );

    let out = run("stale-handle");
    let (stdout, stderr) = child_output(&out);
    assert!(
        !out.status.success(),
        "a stale handle has to stop the native; it exited {:?} and printed:\n{stdout}{stderr}",
        out.status
    );
    assert!(
        stderr.contains("jni: reference"),
        "the refusal has to name the stale reference; the native saw:\n{stderr}"
    );

    let out = run("carried");
    let (stdout, stderr) = child_output(&out);
    assert!(
        out.status.success(),
        "carrying a reference out of a frame is legal; the native saw:\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains(
            "frames: the carried reference is live and names the object it was made from"
        ),
        "the carried reference has to be live in the frame below; the native saw:\n{stdout}"
    );
}
