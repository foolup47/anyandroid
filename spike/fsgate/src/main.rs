//! The TLS gate (docs/DECISIONS.md entry 113).
//!
//! Two modes and one object. `--inspect` reads the guest's ELF file and prints the plan the loader will
//! follow, which is a row that runs on any host, including the one that cuts the bundle. The other mode maps
//! the guest, gives a thread a thread pointer of its own and reads the guest's own values back, and that runs
//! on Windows only: it sets a thread's `%fs` base, and this crate does not pretend to do that anywhere else.
//!
//! Everything the loader hands the guest is called with the guest's own ABI (`sysv64`), because the guest is a
//! Linux object: a function this loader exposes as `system` would take its arguments in the wrong registers and
//! the guest would read a value that never came from the loader.

mod elf;
mod fault;
#[cfg(windows)]
mod gate;
mod tls;

use std::collections::BTreeMap;

/// The only two names the loader answers. A third import is refused by name rather than resolved to nothing.
pub const ANSWERED: [&str; 2] = ["__tls_get_addr", "__stack_chk_fail"];

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("--inspect") => match arguments.get(1) {
            Some(path) => inspect(path),
            None => refuse("--inspect needs the object to read"),
        },
        Some(path) => run(path, &arguments[1..]),
        None => refuse("usage: fs-gate --inspect <guest.so>, or fs-gate <guest.so> on Windows"),
    }
}

pub fn refuse(message: &str) -> ! {
    println!("fs-gate: {}", message);
    std::process::exit(2)
}

pub fn read_object(path: &str) -> elf::Object {
    let bytes = std::fs::read(path).unwrap_or_else(|error| refuse(&format!("{}: {}", path, error)));
    elf::Object::parse(bytes).unwrap_or_else(|error| refuse(&format!("{}: {}", path, error)))
}

fn run(path: &str, arguments: &[String]) -> ! {
    #[cfg(windows)]
    gate::run(path, arguments);
    #[cfg(not(windows))]
    {
        let _ = (path, arguments);
        refuse("the gate sets a thread's %fs base, and only the Windows job does that: --inspect prints the plan here")
    }
}

fn inspect(path: &str) {
    let object = read_object(path);
    println!("fs-gate: inspect: {} ({} bytes, ELF64 x86_64)", path, object.bytes.len());
    let layout = object
        .tls_layout()
        .unwrap_or_else(|| refuse("no PT_TLS: the object carries no thread-local storage to place"));
    println!(
        "fs-gate: tls: PT_TLS memsz {} align {}, so the block is {} bytes and the thread pointer sits at its end",
        layout.memsz,
        layout.align,
        layout.block_size()
    );
    for symbol in object.tls_symbols() {
        println!(
            "fs-gate: tls: {} at st_value {}, which is {} from the thread pointer",
            symbol.name,
            symbol.value,
            layout.tpoff(symbol.value)
        );
    }
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for relocation in &object.relocations {
        *kinds.entry(relocation.kind()).or_insert(0) += 1;
    }
    println!(
        "fs-gate: relocations {}: {}",
        object.relocations.len(),
        kinds
            .iter()
            .map(|(kind, count)| format!("{} {}", kind, count))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for relocation in &object.relocations {
        println!(
            "fs-gate: relocation at 0x{:x}: {} {}",
            relocation.at(),
            relocation.kind(),
            relocation.name().unwrap_or("-")
        );
    }
    let imports = object.imports();
    println!("fs-gate: imports {}: {}", imports.len(), imports.join(", "));
    let needed = object.needed();
    println!(
        "fs-gate: needed {}: {}",
        needed.len(),
        if needed.is_empty() { "none".to_string() } else { needed.join(", ") }
    );
    match object.init() {
        Some(at) => println!("fs-gate: DT_INIT at 0x{:x}", at),
        None => println!("fs-gate: DT_INIT: none, so the loader has no initialiser to run"),
    }
    match object.init_array() {
        Some((at, size)) => println!("fs-gate: DT_INIT_ARRAY at 0x{:x}, {} entries", at, size / 8),
        None => println!("fs-gate: DT_INIT_ARRAY: none, so the loader has no array to run"),
    }
    for name in ["JNI_OnLoad", "gate_read_initial_exec", "gate_read_global_dynamic"] {
        match object.symbol(name) {
            Some(symbol) => println!("fs-gate: entry point {} at 0x{:x}", name, symbol.value),
            None => println!("fs-gate: entry point {}: NOT in the dynamic symbol table", name),
        }
    }
    let unanswerable: Vec<&str> = imports
        .iter()
        .map(String::as_str)
        .filter(|name| !ANSWERED.contains(name))
        .collect();
    println!(
        "fs-gate: plan: every relocation is one this loader applies and every import is one it answers: {}",
        if unanswerable.is_empty() { "ok" } else { "WRONG" }
    );
    println!(
        "fs-gate: plan: %fs:0x28 is {} bytes past the thread pointer, so the block is followed by {} bytes of tail the loader allocates with it and the canary goes there",
        0x28, gate_tail()
    );
    if !unanswerable.is_empty() {
        refuse(&format!("the object imports {}, which this loader does not answer", unanswerable.join(", ")))
    }
}

/// The tail past the thread pointer, which has to hold the canary slot at `%fs:0x28` and its 8 bytes.
pub fn gate_tail() -> usize {
    64
}
