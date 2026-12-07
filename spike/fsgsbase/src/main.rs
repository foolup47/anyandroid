//! The %fs thread-local storage spike (docs/DECISIONS.md entry 80).
//!
//! The question: can a guest that addresses its thread-local storage through %fs run inside our
//! Windows x64 process, where the host's own thread-local storage goes through %gs, without either
//! disturbing the other.
//!
//! This binary is the measurement. It is not part of the product: nothing under crates/ reads it, it
//! is not a member of the product workspace, and only .github/workflows/tls-spike.yml builds it.
//!
//! The instructions that can fault run in child processes, so a fault is an exit code the parent can
//! print instead of a run with no output at all.
//!
//! Readings that shaped this file are recorded in NOTICE: the FSGSBASE instructions and their #UD
//! conditions from the Intel SDM (via felixcloutier.com/x86/rdfsbase:rdgsbase), the x64 CONTEXT
//! layout from Microsoft's winnt.h reference, and SetThreadContext's remark that a running thread's
//! context must not be set.

use std::process::Command;

thread_local! {
    /// The host's own thread-local storage. On Windows x64 the compiler reaches it through %gs; on
    /// Linux x86_64 through %fs. Reading it before, during and after the guest's window is the half
    /// of the question that matters most: the guest must not be able to break the host.
    static HOST_TLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0x5A5A_5A5A_5A5A_5A5A) };
}

fn main() {
    match std::env::args().nth(1).unwrap_or_default().as_str() {
        "child" => child_fs(),
        "child-ctx" => child_ctx(),
        _ => parent(),
    }
}

fn parent() {
    println!("tls-fs spike (docs/DECISIONS.md entry 80)");
    println!("os: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("cpu: {}", cpu_brand());
    let (ebx, fsgsbase, avx512f) = cpuid_leaf7_ebx();
    println!(
        "cpuid leaf 7 subleaf 0 ebx=0x{ebx:08x} fsgsbase (ebx bit 0)={fsgsbase} avx512f (ebx bit 16)={avx512f}"
    );
    println!(
        "note: CR4.FSGSBASE is bit 16 of CR4, which user mode cannot read; the instructions fault when it is 0 even if the CPUID bit is 1"
    );

    run_child(
        "child",
        "the %fs probe (rdfsbase / wrfsbase / fs-relative store and load)",
    );
    // The only other documented route to a thread's segment registers. It is measured whether or not
    // the %fs probe worked, because "what it returns" is the answer to the fallback question.
    #[cfg(target_os = "windows")]
    run_child("child-ctx", "SetThreadContext on a suspended thread");
}

/// Run one child mode in its own process, so a fault is an exit code this parent can print.
fn run_child(mode: &str, what: &str) {
    println!("---- {what}");
    let exe = std::env::current_exe().expect("current_exe");
    let out = Command::new(exe)
        .arg(mode)
        .output()
        .expect("spawn the child probe");
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        println!("child: printed nothing before it stopped");
    } else {
        for line in text.lines() {
            println!("child: {line}");
        }
    }
    match out.status.code() {
        Some(code) => println!("child exit code {code} (0x{:08x})", code as u32),
        None => println!("child exit code: none, the child was terminated by a signal"),
    }
}

fn child_fs() {
    let tls_before = HOST_TLS.with(|c| c.get());
    println!("host tls before: 0x{tls_before:016x}");
    let base_before = unsafe { read_fs_base() };
    println!("fs base before: 0x{base_before:016x}");

    // The guest's own storage: a scratch buffer standing in for a guest's TLS block.
    let buf = Box::leak(vec![0u64; 8].into_boxed_slice());
    let guest = buf.as_mut_ptr() as u64;
    println!("guest buffer: 0x{guest:016x}");
    println!("about to execute wrfsbase 0x{guest:016x}");

    // From here to the restore nothing may touch the host's own thread-local storage by name: on
    // Linux that storage is %fs, and %fs now points at the guest's buffer.
    unsafe { write_fs_base(guest) };
    let read0 = unsafe { fs_store_load(0, 0x1122_3344_5566_7788) };
    let read8 = unsafe { fs_store_load(8, 0x99AA_BBCC_DDEE_FF00) };
    // The host's storage during the window, where the host does not use %fs for it.
    #[cfg(target_os = "windows")]
    let tls_during = HOST_TLS.with(|c| c.get());
    unsafe { write_fs_base(base_before) };

    println!("value read back through fs:[0]: 0x{read0:016x}");
    println!("value read back through fs:[8]: 0x{read8:016x}");
    #[cfg(target_os = "windows")]
    println!("host tls during the window: 0x{tls_during:016x}");
    let base_after = unsafe { read_fs_base() };
    let tls_after = HOST_TLS.with(|c| c.get());
    println!("fs base after restore: 0x{base_after:016x}");
    println!("host tls after: 0x{tls_after:016x}");
    println!("host tls unchanged: {}", tls_before == tls_after);
}

/// The documented route, measured: write SegFs through SetThreadContext and read it back through
/// GetThreadContext. The documentation says not to set a running thread's context, so this runs on a
/// second thread that is suspended for the write.
///
/// A CONTEXT is 1232 bytes on x64 and its layout is fixed by winnt.h: ContextFlags at offset 48 and
/// SegFs at 62. Only those two are written.
#[cfg(target_os = "windows")]
fn child_ctx() {
    use std::sync::atomic::{AtomicBool, Ordering};

    #[repr(C, align(16))]
    struct Context([u8; 1232]);

    extern "system" {
        fn GetThreadContext(thread: isize, context: *mut Context) -> i32;
        fn SetThreadContext(thread: isize, context: *const Context) -> i32;
        fn GetLastError() -> u32;
        fn CreateThread(
            attributes: *mut core::ffi::c_void,
            stack_size: usize,
            start: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
            parameter: *mut core::ffi::c_void,
            flags: u32,
            id: *mut u32,
        ) -> isize;
        fn SuspendThread(thread: isize) -> u32;
        fn ResumeThread(thread: isize) -> u32;
        fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
        fn CloseHandle(handle: isize) -> i32;
    }

    const CONTEXT_AMD64: u32 = 0x0010_0000;
    const CONTEXT_SEGMENTS: u32 = 0x0000_0004;

    static RUN: AtomicBool = AtomicBool::new(true);
    unsafe extern "system" fn worker(_: *mut core::ffi::c_void) -> u32 {
        while RUN.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        0
    }

    fn put_u32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u16(b: &mut [u8], at: usize, v: u16) {
        b[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn get_u16(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
    }

    let mut id = 0u32;
    let thread = unsafe {
        CreateThread(
            std::ptr::null_mut(),
            0,
            worker,
            std::ptr::null_mut(),
            0,
            &mut id,
        )
    };
    if thread == 0 {
        println!("CreateThread failed, last error {}", unsafe {
            GetLastError()
        });
        return;
    }
    println!("worker thread created, id {id}");
    let suspended = unsafe { SuspendThread(thread) };
    println!("SuspendThread returned {suspended} (the previous suspend count)");

    let mut ctx = Context([0u8; 1232]);
    put_u32(&mut ctx.0, 48, CONTEXT_AMD64 | CONTEXT_SEGMENTS);
    let got = unsafe { GetThreadContext(thread, &mut ctx) };
    let err = unsafe { GetLastError() };
    let before = get_u16(&ctx.0, 62);
    println!(
        "GetThreadContext(CONTEXT_SEGMENTS) returned {got} (last error {err}), SegFs=0x{before:04x}"
    );

    put_u16(&mut ctx.0, 62, 0x1234);
    let set = unsafe { SetThreadContext(thread, &ctx) };
    let set_err = unsafe { GetLastError() };
    println!("SetThreadContext with SegFs=0x1234 returned {set} (last error {set_err})");

    let mut after = Context([0u8; 1232]);
    put_u32(&mut after.0, 48, CONTEXT_AMD64 | CONTEXT_SEGMENTS);
    let got2 = unsafe { GetThreadContext(thread, &mut after) };
    let after_err = unsafe { GetLastError() };
    println!(
        "GetThreadContext again returned {got2} (last error {after_err}), SegFs=0x{:04x} (was 0x{before:04x})",
        get_u16(&after.0, 62)
    );

    let resumed = unsafe { ResumeThread(thread) };
    println!("ResumeThread returned {resumed}");
    RUN.store(false, Ordering::Relaxed);
    unsafe {
        WaitForSingleObject(thread, 5000);
        CloseHandle(thread);
    }
    println!("worker thread stopped");
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
fn child_ctx() {}

#[cfg(target_arch = "x86_64")]
fn cpu_brand() -> String {
    use core::arch::x86_64::__cpuid;
    let mut bytes = [0u8; 48];
    for i in 0..3u32 {
        let r = __cpuid(0x8000_0002 + i);
        for (j, v) in [r.eax, r.ebx, r.ecx, r.edx].iter().enumerate() {
            let at = i as usize * 16 + j * 4;
            bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&bytes)
        .split('\0')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Leaf 7 subleaf 0 EBX, and the two bits read from it: FSGSBASE is bit 0, AVX512F is bit 16. (The
/// CR4 control bit of the same name is bit 16 of CR4, not of EBX.)
#[cfg(target_arch = "x86_64")]
fn cpuid_leaf7_ebx() -> (u32, u32, u32) {
    let r = core::arch::x86_64::__cpuid_count(7, 0);
    (r.ebx, r.ebx & 1, (r.ebx >> 16) & 1)
}

/// The current thread's %fs base. Faults with #UD where the CPU or the OS does not offer FSGSBASE.
#[cfg(target_arch = "x86_64")]
unsafe fn read_fs_base() -> u64 {
    let base: u64;
    core::arch::asm!("rdfsbase {}", out(reg) base, options(nostack, nomem));
    base
}

/// Set the current thread's %fs base. Faults with #UD where the CPU or the OS does not offer FSGSBASE.
#[cfg(target_arch = "x86_64")]
unsafe fn write_fs_base(base: u64) {
    core::arch::asm!("wrfsbase {}", in(reg) base, options(nostack, nomem));
}

/// Store `value` at %fs:`off` and read it back through %fs, so the mechanism is shown working.
#[cfg(target_arch = "x86_64")]
unsafe fn fs_store_load(off: u64, value: u64) -> u64 {
    let read: u64;
    core::arch::asm!(
        "mov qword ptr fs:[{off}], {value}",
        "mov {read}, qword ptr fs:[{off}]",
        off = in(reg) off,
        value = in(reg) value,
        read = out(reg) read,
        options(nostack)
    );
    read
}

#[cfg(not(target_arch = "x86_64"))]
fn cpu_brand() -> String {
    "unknown (this probe is written for x86_64)".to_string()
}

#[cfg(not(target_arch = "x86_64"))]
fn cpuid_leaf7_ebx() -> (u32, u32, u32) {
    (0, 0, 0)
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn read_fs_base() -> u64 {
    panic!("this probe is written for x86_64")
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn write_fs_base(_base: u64) {
    panic!("this probe is written for x86_64")
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn fs_store_load(_off: u64, _value: u64) -> u64 {
    panic!("this probe is written for x86_64")
}
