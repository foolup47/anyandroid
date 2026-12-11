//! Read a shared object with our own parser and print what it holds, for either machine the parser knows.
//!
//! usage: elfdump <file>
//!
//! This is a reading tool, not a loader: it maps nothing and executes nothing. It exists so the parser can be
//! compared against `readelf` on the same bytes, and so an AArch64 object can be read without any of the
//! execution path that is still x86_64-only.

use anyandroid_loader::elf::{Machine, Object};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let strict = args.iter().any(|a| a == "--strict");
    let file = match args.iter().skip(1).find(|a| !a.starts_with("--")) {
        Some(f) => f.clone(),
        None => {
            eprintln!("usage: elfdump [--strict] <file>");
            return ExitCode::from(2);
        }
    };
    if strict {
        // The strict entry point is the one every caller that loads or executes uses, and it accepts x86_64
        // only. This mode exists so that refusal can be shown on a file for another machine.
        let bytes = match std::fs::read(&file) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("elfdump: cannot read {file}: {e}");
                return ExitCode::from(1);
            }
        };
        return match Object::parse(bytes) {
            Ok(_) => {
                println!("strict accepted {file}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                println!("strict refused {file}: {e:?}");
                ExitCode::from(3)
            }
        };
    }
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("elfdump: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let object = match Object::parse_any(bytes) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("elfdump: {} was refused: {e:?}", args[1]);
            return ExitCode::from(1);
        }
    };
    let machine = match object.machine {
        Machine::X86_64 => "x86_64",
        Machine::AArch64 => "aarch64",
    };
    // PT_LOAD is 1: the segments a loader maps, as against the headers, the dynamic table and the rest.
    let loads = object.segments.iter().filter(|s| s.kind == 1).count();
    let undefined = object.symbols.iter().filter(|s| !s.defined).count();
    println!("machine {machine}");
    println!("segments {} loads {loads}", object.segments.len());
    println!("symbols {} undefined {undefined}", object.symbols.len());
    println!("relocations {}", object.relocations.len());
    // DT_NEEDED is 1 and its value is an offset into the dynamic string table, whose address is DT_STRTAB (5).
    // A string's offset is not a file offset, so it goes through the string table's own address first.
    let strtab = object
        .dynamic
        .iter()
        .find(|(tag, _)| *tag == 5)
        .map(|(_, value)| *value);
    let mut needed = Vec::new();
    for (tag, value) in &object.dynamic {
        if *tag == 1 {
            if let Some(offset) = strtab
                .and_then(|table| object.file_offset(table + value))
                .filter(|offset| (*offset as usize) < object.bytes.len())
            {
                let bytes = &object.bytes[offset as usize..];
                let end = bytes.iter().position(|b| *b == 0).unwrap_or(0);
                needed.push(String::from_utf8_lossy(&bytes[..end]).to_string());
            }
        }
    }
    println!("needed {} {}", needed.len(), needed.join(" "));
    ExitCode::SUCCESS
}
