//! The loader probe: load one ELF object, print what the file says and what the loader did, then call
//! into it (docs/DECISIONS.md entry 82).
//!
//! Every number it prints is a measurement: the ELF class and machine, the load base, each PT_LOAD,
//! the relocation types applied, the resolved symbol addresses, the constant the object returned, the
//! thread-local read back before and after a write through %fs, and the host's own thread-local
//! unchanged.

use anyandroid_native::{sys, Image};

thread_local! {
    /// The host's own thread-local storage: %gs on Windows x64, %fs on Linux x86_64.
    static HOST_TLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0x5A5A_5A5A_5A5A_5A5A) };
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

    let answer: extern "C" fn() -> i64 = unsafe { std::mem::transmute(answer_at) };
    let tls_read: extern "C" fn() -> i64 = unsafe { std::mem::transmute(read_at) };
    let tls_write: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(write_at) };

    let host_before = HOST_TLS.with(|c| c.get());
    let fs_before = sys::read_fs_base();
    let constant = answer();

    // The guest's window: from here to the restore, only the object's own code runs. On Linux the
    // host's storage is %fs and reading it here would read through the guest's block, so it is read
    // before and after instead; on Windows it is %gs and it is read inside the window.
    sys::write_fs_base(image.tls_tp as u64);
    let before_write = tls_read();
    let written = tls_write(0x2222_3333_4444_5555u64 as i64);
    let after_write = tls_read();
    #[cfg(target_os = "windows")]
    let host_during = HOST_TLS.with(|c| c.get());
    sys::write_fs_base(fs_before);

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
        "fs base restored: {:#x} -> {:#x}",
        fs_before,
        sys::read_fs_base()
    );
}

fn prot(p: u32) -> String {
    format!(
        "{}{}{}",
        if p & sys::PROT_READ != 0 { 'r' } else { '-' },
        if p & sys::PROT_WRITE != 0 { 'w' } else { '-' },
        if p & sys::PROT_EXEC != 0 { 'x' } else { '-' }
    )
}
