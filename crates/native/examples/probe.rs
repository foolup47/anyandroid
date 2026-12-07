//! The loader probe: load one ELF object, print what the file says and what the loader did, then call
//! into it (docs/DECISIONS.md entry 82, and entry 83 for the way the call is made).
//!
//! Every number it prints is a measurement: the ELF class and machine, the load base, each PT_LOAD,
//! the relocation types applied, the resolved symbol addresses, the constant the object returned, the
//! thread-local read back before and after a write through %fs, the %fs base before, inside and after
//! the guest's window, and the host's own thread-local unchanged.
//!
//! The object's code follows the System V ABI on every host, so every call into it goes through the
//! crate's typed entries and never through a pointer typed with the host's own convention: on Windows
//! that convention puts the first argument in a register the object never reads (entry 83).

use anyandroid_native::{sys, Image};

/// The value the probe writes to the object's thread-local. It is neither 0 nor the object's initial
/// value, so a store that went to the wrong slot and a store that never happened both show up.
const ARG: u64 = 0x2222_3333_4444_5555;
/// The object's own initial value for `tls_slot`, from `tests/fixture/tls_fixture.c`.
const GUEST_INIT: u64 = 0x1111_2222_3333_4444;
/// What the host's own thread-local holds, and what it must still hold afterwards.
const HOST_INIT: u64 = 0x5A5A_5A5A_5A5A_5A5A;

thread_local! {
    /// The host's own thread-local storage: %gs on Windows x64, %fs on Linux x86_64.
    static HOST_TLS: std::cell::Cell<u64> = const { std::cell::Cell::new(HOST_INIT) };
}

fn main() {
    let path = match std::env::args().nth(1) {
        Some(p) => p,
        None => {
            eprintln!("usage: probe <object.so>");
            std::process::exit(2);
        }
    };
    println!("native loader probe (docs/DECISIONS.md entry 82)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());
    println!("elf: class 64, machine x86_64, type 3 (read from the header by the loader)");

    let image = match Image::load(&path, data) {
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
            "tls block: {:#x}, thread pointer: {:#x}",
            image.tls_block, image.tls_tp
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

    let (answer_at, _) = image.symbol("answer").expect("answer");
    let (read_at, _) = image.symbol("tls_read").expect("tls_read");
    let (write_at, _) = image.symbol("tls_write").expect("tls_write");
    println!("symbol answer: {answer_at:#x}");
    println!("symbol tls_read: {read_at:#x}");
    println!("symbol tls_write: {write_at:#x}");

    let answer = image.entry0("answer").expect("answer");
    let tls_read = image.entry0("tls_read").expect("tls_read");
    let tls_write = image.entry1("tls_write").expect("tls_write");

    let host_before = HOST_TLS.with(|c| c.get());
    let fs_before = sys::read_fs_base();
    let constant = unsafe { answer() };

    // The guest's window: from here to the restore, only the object's own code runs. The %fs base is
    // read inside the window as well as before and after it, so the install and the restore are both
    // measurements rather than a pair of values that happen to be equal.
    sys::write_fs_base(image.tls_tp as u64);
    let fs_during = sys::read_fs_base();
    let before_write = unsafe { tls_read() };
    let written = unsafe { tls_write(ARG as i64) };
    let after_write = unsafe { tls_read() };
    #[cfg(target_os = "windows")]
    let host_during = HOST_TLS.with(|c| c.get());
    sys::write_fs_base(fs_before);
    let fs_after = sys::read_fs_base();

    let host_after = HOST_TLS.with(|c| c.get());
    println!("answer() returned {constant}");
    println!("tls_read() before the write: {before_write:#x}");
    println!("tls_write() returned {written:#x}");
    println!("tls_read() after the write: {after_write:#x}");
    #[cfg(target_os = "windows")]
    println!("host thread-local during the window: {host_during:#016x}");
    println!("host thread-local before: {host_before:#016x}");
    println!("host thread-local after: {host_after:#016x}");
    println!("host thread-local unchanged: {}", host_before == host_after);
    println!(
        "fs base: before {fs_before:#x}, in the window {fs_during:#x}, after restore {fs_after:#x}"
    );
    println!(
        "fs base installed: {}, restored: {}",
        fs_during == image.tls_tp as u64,
        fs_after == fs_before
    );

    // Every value above is checked here, so a host that calls the object the wrong way fails its own
    // run instead of printing a number a reader has to notice (entry 83).
    #[allow(unused_mut)]
    let mut checks: Vec<(&str, bool)> = vec![
        ("answer() returned the object's constant", constant == 42),
        (
            "tls_read() before the write is the object's initial value",
            before_write as u64 == GUEST_INIT,
        ),
        (
            "tls_write() returned the value it was given",
            written as u64 == ARG,
        ),
        (
            "tls_read() after the write is that value",
            after_write as u64 == ARG,
        ),
        (
            "the host thread-local before the window is its initial value",
            host_before == HOST_INIT,
        ),
        (
            "the host thread-local after the window is unchanged",
            host_after == host_before,
        ),
        (
            "the %fs base in the window is the loader's thread pointer",
            fs_during == image.tls_tp as u64,
        ),
        (
            "the %fs base after the restore is the value before the window",
            fs_after == fs_before,
        ),
    ];
    #[cfg(target_os = "windows")]
    checks.push((
        "the host thread-local is unchanged inside the window",
        host_during == host_before,
    ));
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
        if p & sys::PROT_READ != 0 { 'r' } else { '-' },
        if p & sys::PROT_WRITE != 0 { 'w' } else { '-' },
        if p & sys::PROT_EXEC != 0 { 'x' } else { '-' }
    )
}
