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
        // Raw writes, not eprintln: this runs in a signal handler, where the allocator and the stdio lock may be held by
        // whatever died (docs/DECISIONS.md entry 412).
        unsafe {
            raw_write(2, b"unwind-probe: died on signal ");
            raw_write_number(2, sig as u64);
            raw_write(2, b" at pc 0x");
            raw_write_hex(2, pc);
            raw_write(2, b", faulting address 0x");
            raw_write_hex(2, addr as u64);
            raw_write(2, b"\n");
            // Which object the pc is in, for the price of one read: a pc in a library names the library.
            let mut buf = [0u8; 8192];
            let fd = raw_syscall3(2, MAPS_PATH.as_ptr() as i64, 0, 0);
            if fd < 0 {
                raw_write(
                    2,
                    b"unwind-probe: /proc/self/maps could not be opened in the fault handler\n",
                );
            } else {
                let n = raw_syscall3(0, fd, buf.as_mut_ptr() as i64, buf.len() as i64);
                raw_syscall3(3, fd, 0, 0);
                if n > 0 {
                    for line in buf[..n as usize].split(|b| *b == b'\n') {
                        let Some(space) = line.iter().position(|b| *b == b' ') else {
                            continue;
                        };
                        let range = &line[..space];
                        let Some(dash) = range.iter().position(|b| *b == b'-') else {
                            continue;
                        };
                        let lo = parse_hex(&range[..dash]);
                        let hi = parse_hex(&range[dash + 1..]);
                        if pc >= lo && pc < hi {
                            raw_write(2, b"unwind-probe: the pc is in ");
                            raw_write(2, line);
                            raw_write(2, b"\n");
                            break;
                        }
                    }
                }
            }
            // The return address on the stack when the signal arrived. abort's frame is deeper than a few words, so
            // the scan is 128 words and only the ones that fall in an executable mapping are printed, each with the
            // mapping's path and the file offset a symbolizer wants: the address minus the mapping's base plus that
            // mapping's own file offset. The unmapped count is one line rather than one line each
            // (docs/DECISIONS.md entry 415).
            let rsp = *(ctx.add(40 + 15 * 8) as *const u64);
            let mut maps = [0u8; 32768];
            let maps_fd = raw_syscall3(2, MAPS_PATH.as_ptr() as i64, 0, 0);
            let maps_len = if maps_fd >= 0 {
                let n = raw_syscall3(0, maps_fd, maps.as_mut_ptr() as i64, maps.len() as i64);
                raw_syscall3(3, maps_fd, 0, 0);
                if n > 0 {
                    n as usize
                } else {
                    0
                }
            } else {
                0
            };
            let mut skipped = 0u64;
            let mut not_executable = 0u64;
            let mut executable = 0u64;
            for index in 0..128u64 {
                let word = *(rsp as *const u64).add(index as usize);
                let mut found = false;
                for line in maps[..maps_len].split(|b| *b == b'\n') {
                    let mut fields = line.split(|b| *b == b' ');
                    let Some(range) = fields.next() else { continue };
                    let Some(dash) = range.iter().position(|b| *b == b'-') else {
                        continue;
                    };
                    let lo = parse_hex(&range[..dash]);
                    let hi = parse_hex(&range[dash + 1..]);
                    if word < lo || word >= hi {
                        continue;
                    }
                    found = true;
                    let perms = fields.next().unwrap_or(b"----");
                    if perms.first() != Some(&b'r') || perms.get(2) != Some(&b'x') {
                        not_executable += 1;
                        break;
                    }
                    executable += 1;
                    let file_offset = parse_hex(fields.next().unwrap_or(b"0"));
                    let mut rest = fields;
                    let mut path: &[u8] = b"";
                    for field in rest.by_ref() {
                        if field.first() == Some(&b'/') {
                            path = field;
                            break;
                        }
                    }
                    raw_write(2, b"unwind-probe: stack code word ");
                    raw_write_number(2, index);
                    raw_write(2, b" at 0x");
                    raw_write_hex(2, word);
                    raw_write(2, b" file+0x");
                    raw_write_hex(2, word - lo + file_offset);
                    raw_write(2, b" ");
                    raw_write(
                        2,
                        if path.is_empty() {
                            b"[anonymous]"
                        } else {
                            path
                        },
                    );
                    raw_write(2, b"\n");
                    break;
                }
                if !found {
                    skipped += 1;
                }
            }
            // Three buckets, so a reader can see that 128 words were scanned and where the rest went
            // (docs/DECISIONS.md entry 416).
            raw_write(2, b"unwind-probe: stack words scanned 128: ");
            raw_write_number(2, executable);
            raw_write(2, b" executable, ");
            raw_write_number(2, not_executable);
            raw_write(2, b" in non-executable mappings, ");
            raw_write_number(2, skipped);
            raw_write(2, b" outside any mapping\n");
            signal(sig, 0);
            raise(sig);
        }
    }

    /// `/proc/self/maps`, NUL-terminated, for the fault handler.
    const MAPS_PATH: &[u8] = b"/proc/self/maps\0";

    /// A raw `write(2)`, because the handler runs where stdio may be locked.
    unsafe fn raw_write(fd: i64, bytes: &[u8]) {
        let _ = raw_syscall3(1, fd, bytes.as_ptr() as i64, bytes.len() as i64);
    }

    unsafe fn raw_write_hex(fd: i64, mut value: u64) {
        let mut digits = [0u8; 16];
        let mut at = digits.len();
        loop {
            at -= 1;
            let digit = (value & 0xf) as u8;
            digits[at] = if digit < 10 {
                b'0' + digit
            } else {
                b'a' + digit - 10
            };
            value >>= 4;
            if value == 0 {
                break;
            }
        }
        raw_write(fd, &digits[at..]);
    }

    unsafe fn raw_write_number(fd: i64, mut value: u64) {
        let mut digits = [0u8; 20];
        let mut at = digits.len();
        loop {
            at -= 1;
            digits[at] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        raw_write(fd, &digits[at..]);
    }

    /// Three-argument syscalls: open, read, write and close are all this shape on this host.
    unsafe fn raw_syscall3(number: i64, a: i64, b: i64, c: i64) -> i64 {
        let result: i64;
        std::arch::asm!(
            "syscall",
            inlateout("rax") number => result,
            in("rdi") a,
            in("rsi") b,
            in("rdx") c,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack)
        );
        result
    }

    fn parse_hex(bytes: &[u8]) -> u64 {
        let mut value = 0u64;
        for b in bytes {
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u64,
                b'a'..=b'f' => (b - b'a' + 10) as u64,
                _ => return value,
            };
            value = value * 16 + digit;
        }
        value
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
            if *seen >= 64 {
                // `_URC_END_OF_STACK` from gcc 11's `unwind.h` line 72. The cap is 64 so that a walk which cannot go on
                // reports the unwinder's own reason rather than this callback's cap (docs/DECISIONS.md entry 413).
                return 5;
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
/// What a walk of the loaded objects would hand an unwinder for the object containing `symbol`'s address: the bias this
/// loader recorded, whether the object carries `PT_GNU_EH_FRAME`, and the address and size it reports. An unwinder whose
/// first frame has no discoverable frame table aborts rather than reporting, so this is printed before any walk
/// (docs/DECISIONS.md entry 412).
fn report_unwind_tables(image: &Image, symbol: &str) {
    let pc = match image.symbol(symbol) {
        Ok((pc, _)) => pc,
        Err(_) => {
            println!(
                "unwind-probe: {symbol} is not in the object, so there is no entry pc to report"
            );
            return;
        }
    };
    println!("unwind-probe: the guest's {symbol} entry pc is {pc:#x}");
    for (base, name, phdr, phnum) in anyandroid_native::phdr_modules() {
        if pc < base || pc >= base + image.size {
            continue;
        }
        println!("unwind-probe: the object holding that pc is {name}, dlpi_addr {base:#x}, {phnum} program header(s)");
        let mut found = false;
        for index in 0..phnum {
            let at = (phdr + index * 56) as *const u8;
            // Elf64_Phdr: p_type at 0, p_offset at 8, p_vaddr at 16, p_filesz at 32, p_memsz at 40.
            let kind = unsafe { std::ptr::read_unaligned(at as *const u32) };
            let vaddr = unsafe { std::ptr::read_unaligned(at.add(16) as *const u64) };
            let filesz = unsafe { std::ptr::read_unaligned(at.add(32) as *const u64) };
            if kind == 0x6474_e550 {
                found = true;
                println!(
                    "unwind-probe: PT_GNU_EH_FRAME at {:#x}, {} bytes, mapped at {:#x}",
                    vaddr,
                    filesz,
                    base + vaddr as usize
                );
            }
        }
        if !found {
            println!("unwind-probe: the object carries no PT_GNU_EH_FRAME, so an unwinder has no frame table to find for it");
        }
    }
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
    report_unwind_tables(&image, "guest_backtrace");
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
