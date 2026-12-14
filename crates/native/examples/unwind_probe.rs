//! What a guest sees today when it unwinds across a boundary we inserted.
//!
//! A4 puts thunks between System V and Windows calling conventions, and the hazard named in the plan is a guest that
//! unwinds across one. Before a thunk exists, this probe measures the answer we already have: it loads
//! `fixtures/thunk/unwind-guest.cpp` - a guest whose exported function raises a C++ exception - and calls it from a Rust
//! frame, so the throw has to cross the boundary this tree's loader inserted. Whatever happens is the current answer,
//! and the row that runs it prints it as a frontier line rather than as a pass or a fail
//! (docs/DECISIONS.md entry 399).

use anyandroid_native::{inspect, register_host_module, shim, Image, SysV2};
use std::io::Write;

/// The fault reporting and the host control, on the hosts that have signals and `_Unwind_Backtrace` under these names.
/// The declarations are POSIX-only and are inside a `cfg(unix)` module so a Windows build does not link them
/// (docs/DECISIONS.md entry 411).
#[cfg(unix)]
mod crash {
    /// The signals a bad call is likely to end in. A bare abort prints nothing, so the only evidence a run leaves is where it
    /// was: this handler prints the signal, the faulting address and the program counter, then restores the default handler
    /// and re-raises, so the process's exit status stays the one the fault would have given it
    /// (docs/DECISIONS.md entry 411).
    #[repr(C)]
    struct SigAction {
        handler: usize,
        mask: [u64; 16],
        flags: i32,
        restorer: usize,
    }

    #[cfg(unix)]
    extern "C" {
        fn sigaction(signum: i32, act: *const SigAction, old: *mut SigAction) -> i32;
        fn raise(sig: i32) -> i32;
        fn signal(sig: i32, handler: usize) -> usize;
        fn _Unwind_Backtrace(cb: extern "C" fn(*mut u8, *mut u8) -> i32, arg: *mut u8) -> i32;
        fn _Unwind_GetIP(ctx: *mut u8) -> usize;
    }

    const SA_SIGINFO: i32 = 4;

    extern "C" fn on_fault(sig: i32, info: *mut u8, ctx: *mut u8) {
        // siginfo_t's si_addr sits at offset 16 on this host, and ucontext_t's uc_mcontext at 40, whose gregs[16] is the
        // program counter. Both are this host's layouts and are named here rather than assumed silently.
        let addr = unsafe { *(info.add(16) as *const usize) };
        let pc = unsafe { *(ctx.add(40 + 16 * 8) as *const u64) };
        eprintln!("unwind-probe: died on signal {sig} at pc {pc:#x}, faulting address {addr:#x}");
        unsafe {
            signal(sig, 0);
            raise(sig);
        }
    }

    pub fn install_fault_reporting() {
        let action = SigAction {
            handler: on_fault as *const () as usize,
            mask: [0; 16],
            flags: SA_SIGINFO,
            restorer: 0,
        };
        for sig in [6, 11, 4, 8] {
            unsafe {
                sigaction(sig, &action, std::ptr::null_mut());
            }
        }
    }

    /// The control that separates this host from the guest: the host's own `_Unwind_Backtrace` on the probe's own stack,
    /// before anything calls into the guest. If this aborts on a host, the problem is the host's unwinder or this binding of
    /// it, not the guest's stack, and the investigation changes shape (docs/DECISIONS.md entry 411).
    extern "C" fn host_frame(ctx: *mut u8, arg: *mut u8) -> i32 {
        let seen = arg as *mut usize;
        let ip = unsafe { _Unwind_GetIP(ctx) };
        unsafe {
            *seen += 1;
            println!("unwind-probe: host walk frame {} ip {:#x}", *seen, ip);
            if *seen >= 8 {
                return 5; // _URC_END_OF_STACK
            }
        }
        0 // _URC_NO_REASON
    }

    pub fn host_walk() {
        let mut seen = 0usize;
        eprintln!("unwind-probe: before the host's own _Unwind_Backtrace");
        let reason = unsafe { _Unwind_Backtrace(host_frame, &mut seen as *mut usize as *mut u8) };
        eprintln!(
            "unwind-probe: after the host's own _Unwind_Backtrace: reason {reason}, {seen} frame(s)"
        );
    }
}

#[cfg(not(unix))]
mod crash {
    pub fn install_fault_reporting() {}
    pub fn host_walk() {}
}
fn main() {
    // Rust's stdout is line buffered already, so this flush is close to a no-op; it is kept because it costs one call and
    // it makes the intent explicit. What actually survives a death in a call is the breadcrumbs below, which go to stderr
    // and are written unbuffered (docs/DECISIONS.md entries 410 and 411).
    let _ = std::io::stdout().flush();
    crash::install_fault_reporting();
    let object = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/thunk/unwind-guest.so".to_string());
    let data = std::fs::read(&object).unwrap_or_else(|e| {
        eprintln!("unwind-probe: {object} could not be read: {e}");
        std::process::exit(2);
    });
    let facts = inspect(&data).expect("the guest's headers");
    for name in &facts.needed {
        register_host_module(name);
    }
    let host = shim::table();
    let image = match Image::load_with(&object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("unwind-probe: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "unwind-probe: {object} loaded, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    // Every resolution line, so a record this loader keeps can be read in a log: `version not honoured` is one of
    // them, and a record nobody can see is the same as no record (docs/DECISIONS.md entry 402).
    for resolution in &image.resolutions {
        println!("unwind-probe: resolution {resolution}");
    }
    // The frames this guest can see, printed before anything throws: the caller's own address is printed here so the
    // walk can be compared with it rather than believed (docs/DECISIONS.md entry 406).
    #[inline(never)]
    fn caller_marker() -> usize {
        caller_marker as *const () as usize
    }
    let walk: unsafe extern "sysv64" fn() -> i64 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn() -> i64>(
            image.symbol("guest_backtrace").expect("guest_backtrace").0,
        )
    };
    let guest_base = anyandroid_native::phdr_modules()
        .last()
        .map(|(base, _, _, _)| *base)
        .unwrap_or(0);
    println!(
        "unwind-probe: the guest is mapped at {guest_base:#x} for {} bytes",
        image.size
    );
    crash::host_walk();
    let marker = caller_marker();
    println!("unwind-probe: the caller's frame is in the function at {marker:#x}");
    // A stack deeper than two, because two frames agree by luck (docs/DECISIONS.md entry 407). Each level prints its
    // own address so the walk's frames can be compared with frames whose address is known.
    #[inline(never)]
    fn level_three(walk: unsafe extern "sysv64" fn() -> i64) -> i64 {
        println!(
            "unwind-probe: level_three is at {:#x}",
            level_three as *const () as usize
        );
        unsafe { walk() }
    }
    #[inline(never)]
    fn level_two(walk: unsafe extern "sysv64" fn() -> i64) -> i64 {
        println!(
            "unwind-probe: level_two is at {:#x}",
            level_two as *const () as usize
        );
        level_three(walk)
    }
    #[inline(never)]
    fn level_one(walk: unsafe extern "sysv64" fn() -> i64) -> i64 {
        println!(
            "unwind-probe: level_one is at {:#x}",
            level_one as *const () as usize
        );
        level_two(walk)
    }
    // Breadcrumbs on stderr, unbuffered, immediately before and after the call: a log with "before" and nothing after
    // says the callback never ran; a log with the guest's own frames says it did (docs/DECISIONS.md entry 411).
    eprintln!("unwind-probe: before the guest's walk");
    let frames = level_one(walk);
    eprintln!("unwind-probe: after the guest's walk");
    println!("unwind-probe: the guest's walk reported {frames} frame(s)");
    // The guest's own catch, which needs nothing from this tree's frames: if this fails, the unwinder is not healthy and
    // the boundary measurement below says nothing (docs/DECISIONS.md entry 407).
    let caught: unsafe extern "sysv64" fn(i64) -> i64 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(i64) -> i64>(
            image
                .symbol("guest_throws_caught")
                .expect("guest_throws_caught")
                .0,
        )
    };
    let value = unsafe { caught(3) };
    println!("unwind-probe: a throw caught inside the guest returned {value}");
    let throwing: SysV2 = unsafe {
        std::mem::transmute::<usize, SysV2>(image.symbol("guest_throws").expect("guest_throws").0)
    };
    println!("unwind-probe: calling guest_throws from a Rust frame");
    let returned = unsafe { throwing(1, 0) };
    println!("unwind-probe: guest_throws returned {returned}, so the exception did not leave it");
}
