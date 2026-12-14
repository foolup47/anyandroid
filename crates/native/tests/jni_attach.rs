//! Attaching a thread: the three properties the design rests on, measured (docs/DECISIONS.md entry 372).
//!
//! * A second thread that attaches gets its own environment, not the first thread's.
//! * The main thread's environment is unchanged after a second thread attaches and detaches.
//! * Attaching and detaching leaves the thread pointer where it was: the guest's `%fs` image is not touched.
//!
//! The environment is reached the way a native reaches it - through the `JavaVM` table's `AttachCurrentThread`,
//! `GetEnv` and `DetachCurrentThread` - so what is measured is the interface, not an internal helper.

use anyandroid_native::javavm::{JavaVm, JNI_EDETACHED, JNI_OK, JNI_VERSION_1_6};
use core::ffi::c_void;

const ATTACH_CURRENT_THREAD: usize = 4;
const DETACH_CURRENT_THREAD: usize = 5;
const GET_ENV: usize = 6;

type Attach = unsafe extern "C" fn(*mut c_void, *mut *mut c_void, *mut c_void) -> i32;
type Detach = unsafe extern "C" fn(*mut c_void) -> i32;
type GetEnv = unsafe extern "C" fn(*mut c_void, *mut *mut c_void, i32) -> i32;

fn entry<T: Copy>(vm: *mut c_void, index: usize) -> T {
    let table = unsafe { *(vm as *const usize) as *const usize };
    let word = unsafe { *table.add(index) };
    assert_ne!(word, 0, "entry {index} is a null pointer");
    unsafe { std::mem::transmute_copy::<usize, T>(&word) }
}

/// The thread pointer's base on this thread, read from the kernel. `arch_prctl(ARCH_GET_FS)` is the only way to read
/// it without assuming the CPU has `rdfsbase`; the call is Linux x86-64's, so the check below is cfg'd.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn fs_base() -> u64 {
    let mut base: u64 = 0;
    let ret: i64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 158i64 => ret,
            in("rdi") 0x1003u64,
            in("rsi") &mut base as *mut u64,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    assert_eq!(ret, 0, "arch_prctl(ARCH_GET_FS) answered {ret}");
    base
}

/// The same reading on Windows, where the host this project exists for lives: `RDFSBASE` is a user-mode instruction
/// wherever `WRFSBASE` works, and our loader uses `WRFSBASE` on this host, so the instruction is there to read the base
/// it wrote. Nothing is substituted if it is not: the test would fault, and that is the finding rather than a fallback.
#[cfg(all(target_arch = "x86_64", target_os = "windows"))]
fn fs_base() -> u64 {
    let base: u64;
    unsafe {
        core::arch::asm!("rdfsbase {}", out(reg) base, options(nomem, nostack, preserves_flags));
    }
    base
}

#[test]
fn a_thread_gets_its_own_environment_and_the_thread_pointer_is_left_alone() {
    let mut vm = JavaVm::new();
    let java_vm = vm.as_java_vm();
    let attach: Attach = entry(java_vm, ATTACH_CURRENT_THREAD);
    let detach: Detach = entry(java_vm, DETACH_CURRENT_THREAD);
    let get_env: GetEnv = entry(java_vm, GET_ENV);

    let mut env: *mut c_void = std::ptr::null_mut();
    assert_eq!(
        unsafe { get_env(java_vm, &mut env, JNI_VERSION_1_6) },
        JNI_EDETACHED,
        "a thread that has not attached has no environment"
    );
    assert!(env.is_null(), "an unattached thread gets a null answer");

    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    let fs_before = fs_base();

    assert_eq!(
        unsafe { attach(java_vm, &mut env, std::ptr::null_mut()) },
        JNI_OK,
        "the attach answered"
    );
    let main_env = env;
    assert!(!main_env.is_null(), "the attach answered an environment");

    let mut again: *mut c_void = std::ptr::null_mut();
    assert_eq!(
        unsafe { get_env(java_vm, &mut again, JNI_VERSION_1_6) },
        JNI_OK,
        "an attached thread answers its environment"
    );
    assert_eq!(again, main_env, "GetEnv answers the same environment");

    let (second_env, second_after) = std::thread::spawn(move || {
        let mut vm = JavaVm::new();
        let java_vm = vm.as_java_vm();
        let attach: Attach = entry(java_vm, ATTACH_CURRENT_THREAD);
        let detach: Detach = entry(java_vm, DETACH_CURRENT_THREAD);
        let get_env: GetEnv = entry(java_vm, GET_ENV);
        let mut env: *mut c_void = std::ptr::null_mut();
        assert_eq!(
            unsafe { attach(java_vm, &mut env, std::ptr::null_mut()) },
            JNI_OK,
            "the second thread attached"
        );
        let own = env;
        let mut after: *mut c_void = std::ptr::null_mut();
        assert_eq!(
            unsafe { get_env(java_vm, &mut after, JNI_VERSION_1_6) },
            JNI_OK,
            "the second thread answers its environment"
        );
        assert_eq!(
            unsafe { detach(java_vm) },
            JNI_OK,
            "the second thread detached"
        );
        (own as usize, after as usize)
    })
    .join()
    .expect("the second thread");

    assert_ne!(
        second_env as *mut c_void, main_env,
        "a second thread gets its own environment, not the first thread's"
    );
    assert_eq!(second_after, second_env, "its GetEnv answered its own");

    let mut still: *mut c_void = std::ptr::null_mut();
    assert_eq!(
        unsafe { get_env(java_vm, &mut still, JNI_VERSION_1_6) },
        JNI_OK,
        "the main thread is still attached"
    );
    assert_eq!(
        still, main_env,
        "the main thread's environment is unchanged after another thread attached and detached"
    );

    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    let fs_during = fs_base();

    assert_eq!(
        unsafe { detach(java_vm) },
        JNI_OK,
        "the main thread detached"
    );
    let mut gone: *mut c_void = std::ptr::null_mut();
    assert_eq!(
        unsafe { get_env(java_vm, &mut gone, JNI_VERSION_1_6) },
        JNI_EDETACHED,
        "a detached thread has no environment again"
    );

    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let fs_after = fs_base();
        assert_eq!(
            fs_before, fs_during,
            "attaching must not move the thread pointer"
        );
        assert_eq!(
            fs_before, fs_after,
            "detaching must not move the thread pointer"
        );
    }
}
