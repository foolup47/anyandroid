//! Relocate a released object and check every slot it wrote (docs/DECISIONS.md entry 337).
//!
//!     relocate <object>
//!
//! This is the applier half of A1 as a measurement rather than a claim: the object is mapped and relocated by the real
//! `map::load`, and then every slot the loader wrote is read back out of the image and compared with a value computed
//! here from the file alone - the load bias plus an addend for `RELATIVE`, the symbol's address plus an addend for
//! `R_X86_64_64`, the symbol's address for `JUMP_SLOT` and `GLOB_DAT`.
//!
//! The imports are given a deterministic address each (`0x7f00_0000_0000` plus sixteen bytes per name) rather than a
//! real one: what is under test is the loader's arithmetic, not the platform's answer, and a resolver that returns
//! distinguishable addresses makes a slot written from the wrong symbol visible instead of merely plausible.

use anyandroid_loader::elf::{Object, Relocation};
use anyandroid_loader::map::{load, Memory};
use anyandroid_loader::platform::Pages;
use std::collections::BTreeMap;

const PROVIDER_BASE: u64 = 0x7f00_0000_0000;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: relocate <object>");
        std::process::exit(2)
    });
    let data = std::fs::read(&path).expect("the object is readable");
    let object = Object::parse(data).expect("the object parses");

    // One distinguishable address per import, in the order the object lists them.
    let mut addresses: BTreeMap<String, u64> = BTreeMap::new();
    for (index, name) in object.imports().iter().enumerate() {
        addresses.insert(name.clone(), PROVIDER_BASE + 16 * (index as u64 + 1));
    }
    let resolve = |name: &str| addresses.get(name).copied();

    let mut pages = Pages::new();
    let loaded = match load(&object, &mut pages, &resolve) {
        Ok(loaded) => loaded,
        Err(error) => {
            println!("relocate: the load failed: {}", error);
            std::process::exit(1);
        }
    };
    println!(
        "relocate: {} relocations, {} imports, load bias 0x{:x}",
        object.relocations.len(),
        addresses.len(),
        loaded.base
    );

    let mut checked: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut mismatched = 0usize;
    for relocation in &object.relocations {
        let at = match loaded.base.checked_add(relocation.at()) {
            Some(at) => at,
            None => {
                println!(
                    "relocate: the slot at 0x{:x} is past the end of the address space",
                    relocation.at()
                );
                std::process::exit(1);
            }
        };
        let (kind, expected) = match relocation {
            Relocation::Relative { addend, .. } => ("RELATIVE", loaded.base.wrapping_add(*addend)),
            Relocation::Absolute { name, addend, .. } => (
                "R_X86_64_64",
                symbol_address(&object, &loaded.base, &resolve, name).wrapping_add(*addend as u64),
            ),
            Relocation::Symbol { name, .. } => (
                "GLOB_DAT/JUMP_SLOT",
                symbol_address(&object, &loaded.base, &resolve, name),
            ),
            Relocation::ModuleId { .. } => ("DTPMOD64", 1),
            Relocation::ModuleOffset { name, addend, .. } => (
                "DTPOFF64",
                object
                    .symbol(name)
                    .map(|symbol| symbol.value.wrapping_add(*addend as u64))
                    .unwrap_or(0),
            ),
            // The two the mapper refuses rather than writing a slot it cannot make true.
            Relocation::ThreadPointerOffset { .. } | Relocation::Descriptor { .. } => continue,
        };
        let mut word = [0u8; 8];
        if let Err(error) = pages.read(at, &mut word) {
            println!(
                "relocate: the slot at 0x{:x} could not be read back: {}",
                at, error
            );
            std::process::exit(1);
        }
        let got = u64::from_le_bytes(word);
        if got != expected {
            mismatched += 1;
            if mismatched <= 5 {
                println!(
                    "relocate: the {} slot at 0x{:x} holds 0x{:x}, and this file says it should hold 0x{:x}",
                    kind, at, got, expected
                );
            }
        }
        *checked.entry(kind).or_insert(0) += 1;
    }

    // How far a mutation of the addend arithmetic could reach: a slot whose addend is zero cannot show it.
    let mut with_addend = 0usize;
    for relocation in &object.relocations {
        match relocation {
            Relocation::Relative { addend, .. } if *addend != 0 => with_addend += 1,
            Relocation::Absolute { addend, .. } if *addend != 0 => with_addend += 1,
            _ => {}
        }
    }
    println!("relocate: {} slot(s) carry a non-zero addend", with_addend);

    for (kind, count) in &checked {
        println!("relocate: {} {} slot(s) checked", kind, count);
    }
    println!(
        "relocate: {} slot(s) checked across {} kind(s), {} mismatched",
        checked.values().sum::<usize>(),
        checked.len(),
        mismatched
    );
    if mismatched > 0 || checked.is_empty() {
        std::process::exit(1);
    }
}

fn symbol_address(
    object: &Object,
    base: &u64,
    resolve: &dyn Fn(&str) -> Option<u64>,
    name: &str,
) -> u64 {
    match object.symbol(name) {
        Some(symbol) => base.wrapping_add(symbol.value),
        None => resolve(name).unwrap_or(0),
    }
}
