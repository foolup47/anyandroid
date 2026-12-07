//! The undefined-symbol probe: load an object that calls out of itself, and refuse one that calls
//! something nobody provides (docs/DECISIONS.md entry 85).
//!
//! What it prints: the load that fails and the symbol it names, then the load that succeeds — the
//! segments, the thread-local block, the relocation types, the symbol addresses — and then what the
//! object did with the host's functions: a sum it checked itself, a pointer it read through, a
//! thread-local it reached through `__tls_get_addr`, and the host function behind the symbol the first
//! attempt left out.
//!
//! The host functions are `extern "sysv64"` for the same reason the crate's call types are (entry 83):
//! the object calls them with the System V ABI, and a Windows host's own convention would put the
//! arguments in registers the object never reads.

use anyandroid_native::{Host, Image, SysV1, SysV2, SysVPtr0};
use std::sync::atomic::{AtomicBool, Ordering};

/// What the host's pointer points at: three bytes the object reads and combines.
const BUFFER: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
/// The object's own initial value for `gd_slot`, from `tests/fixture/undef_fixture.c`.
const GD_INIT: u64 = 0x0b0d_c0de_1234_5678;
/// The value the probe writes into it.
const GD_NEW: u64 = 0x0bad_f00d_dead_beef;
/// What the object asks of the host function behind the symbol the first attempt leaves out.
const MISSING_ARG: i64 = 7;

/// Set for one call, so the host answers with a sum that is deliberately wrong: the object's own check
/// has to notice, or the check is a constant and proves nothing.
static HOST_LIE: AtomicBool = AtomicBool::new(false);

/// The two-argument host function the object calls, and then checks the sum of.
unsafe extern "sysv64" fn host_sum(a: i64, b: i64) -> i64 {
    if HOST_LIE.load(Ordering::Relaxed) {
        a + b + 1
    } else {
        a + b
    }
}

/// The host function that returns a pointer, which the object reads three bytes through.
unsafe extern "sysv64" fn host_buffer() -> *const u8 {
    BUFFER.as_ptr()
}

/// The host function behind the symbol the first load attempt deliberately does not provide.
unsafe extern "sysv64" fn missing_on_purpose(v: i64) -> i64 {
    v * 3 + 1
}

fn main() {
    let path = match std::env::args().nth(1) {
        Some(p) => p,
        None => {
            eprintln!("usage: undefined <object.so>");
            std::process::exit(2);
        }
    };
    println!("undefined-symbol probe (docs/DECISIONS.md entry 85)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());

    // The first attempt: everything the object needs except one symbol, which is meant to be missing.
    let mut partial = Host::new();
    partial
        .add("host_sum", host_sum as SysV2 as usize)
        .add("host_buffer", host_buffer as SysVPtr0 as usize);
    println!(
        "host table, first attempt: {:?} plus __tls_get_addr from the loader",
        partial.names()
    );
    let mut refused = true;
    let mut named = false;
    match Image::load_with(&path, data.clone(), &partial) {
        Ok(_) => {
            refused = false;
            println!("load accepted an object with a symbol nobody provides: that is the defect");
        }
        Err(e) => {
            println!("load refused: {e}");
            named = e.to_string().contains("missing_on_purpose");
        }
    }

    // The second attempt: the same object with the missing symbol provided.
    let mut host = Host::new();
    host.add("host_sum", host_sum as SysV2 as usize)
        .add("host_buffer", host_buffer as SysVPtr0 as usize)
        .add("missing_on_purpose", missing_on_purpose as SysV1 as usize);
    println!(
        "host table, second attempt: {:?} plus __tls_get_addr from the loader",
        host.names()
    );
    let image = match Image::load_with(&path, data, &host) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "load base: {:#x}, span {} bytes ({} pages)",
        image.base,
        image.size,
        image.size / 4096
    );
    for s in &image.segments {
        println!(
            "pt_load[{}]: vaddr {:#x} offset {:#x} filesz {} memsz {} prot {} mapped at {:#x}",
            s.index,
            s.vaddr,
            s.offset,
            s.filesz,
            s.memsz,
            prot(s.prot),
            s.mapped_at
        );
    }
    if let Some(t) = image.tls {
        println!(
            "pt_tls: vaddr {:#x} filesz {} memsz {} align {}",
            t.vaddr, t.filesz, t.memsz, t.align
        );
        println!(
            "tls block: {:#x}, thread pointer: {:#x}, module id: {}",
            image.tls_block, image.tls_tp, image.module
        );
    }
    let mut kinds: Vec<(u32, usize)> = Vec::new();
    for (k, _) in &image.relocations {
        match kinds.iter_mut().find(|(kk, _)| kk == k) {
            Some((_, n)) => *n += 1,
            None => kinds.push((*k, 1)),
        }
    }
    let counts: Vec<String> = kinds
        .iter()
        .map(|(k, n)| format!("type {k} x{n}"))
        .collect();
    println!(
        "relocations: {} applied ({})",
        image.relocations.len(),
        counts.join(", ")
    );
    for name in [
        "check_sum",
        "check_buffer",
        "gd_read",
        "gd_write",
        "call_missing",
    ] {
        let (at, ty) = image.symbol(name).expect(name);
        println!("symbol {name}: {at:#x} (st_info type {ty})");
    }
    let (gd_at, _) = image.symbol("gd_slot").expect("gd_slot");
    println!("symbol gd_slot: {gd_at:#x}");

    let check_sum = image.entry2("check_sum").expect("check_sum");
    let check_buffer = image.entry0("check_buffer").expect("check_buffer");
    let gd_read = image.entry0("gd_read").expect("gd_read");
    let gd_write = image.entry1("gd_write").expect("gd_write");
    let call_missing = image.entry1("call_missing").expect("call_missing");

    // Everything below runs the object's own code. Nothing here reads the host's table directly.
    let sum_right = unsafe { check_sum(20, 22) };
    HOST_LIE.store(true, Ordering::Relaxed);
    let sum_wrong = unsafe { check_sum(20, 21) };
    HOST_LIE.store(false, Ordering::Relaxed);
    let through_pointer = unsafe { check_buffer() };
    let gd_before = unsafe { gd_read() };
    let gd_written = unsafe { gd_write(GD_NEW as i64) };
    let gd_after = unsafe { gd_read() };
    let missing = unsafe { call_missing(MISSING_ARG) };
    let block_after = image.read_u64(gd_at);

    println!("the object's own check of host_sum(20, 22): {sum_right}");
    println!("the object's own check of host_sum(20, 21), with the host answering one too many: {sum_wrong}");
    println!(
        "the host's first three bytes, read through the pointer the object was given: {:#x}",
        through_pointer
    );
    println!("gd_read() through __tls_get_addr, before the write: {gd_before:#x}");
    println!("gd_write() returned {gd_written:#x}");
    println!("gd_read() through __tls_get_addr, after the write: {gd_after:#x}");
    println!("the loader's own read of the same slot: {block_after:#x}");
    println!("missing_on_purpose({MISSING_ARG}) through the object: {missing}");

    let buffer_expected = BUFFER[0] as i64 | ((BUFFER[1] as i64) << 8) | ((BUFFER[2] as i64) << 16);
    let missing_expected = MISSING_ARG * 3 + 1;
    let checks: [(&str, bool); 10] = [
        ("the first load attempt was refused", refused),
        ("the refusal names the missing symbol", named),
        (
            "the object's own check of the sum is 1 when the sum is right",
            sum_right == 1,
        ),
        (
            "the object's own check of the sum is 0 when the host answers wrongly",
            sum_wrong == 0,
        ),
        (
            "the bytes the object read through the host's pointer are the host's buffer",
            through_pointer == buffer_expected,
        ),
        (
            "gd_read() before the write is the object's initial value",
            gd_before as u64 == GD_INIT,
        ),
        (
            "gd_write() returned the value it was given",
            gd_written as u64 == GD_NEW,
        ),
        (
            "gd_read() after the write is that value",
            gd_after as u64 == GD_NEW,
        ),
        (
            "the loader's own read of the slot agrees with the object's",
            block_after == gd_after as u64,
        ),
        (
            "the host function behind the missing symbol was called",
            missing == missing_expected,
        ),
    ];
    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}

fn prot(p: u32) -> String {
    format!(
        "{}{}{}",
        if p & anyandroid_native::sys::PROT_READ != 0 {
            'r'
        } else {
            '-'
        },
        if p & anyandroid_native::sys::PROT_WRITE != 0 {
            'w'
        } else {
            '-'
        },
        if p & anyandroid_native::sys::PROT_EXEC != 0 {
            'x'
        } else {
            '-'
        }
    )
}
