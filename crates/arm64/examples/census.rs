//! Run one instruction word at a time through the interpreter and say what it did with each: executed,
//! refused, or faulted. This is the coverage question asked of a real object rather than of a fixture
//! someone wrote to match the decoder (docs/PLAN-M6.md section 3, Ayman's fourth constraint).
//!
//! usage: census <words>
//!
//! `words` is one `0x<word> <mnemonic>` pair per line, as `scripts/row-arm64-refusals.sh` writes it out of
//! an object's disassembly. The mnemonic is carried through untouched: this program reads the encoding, not
//! the name.
//!
//! Every word starts from the same machine: registers and stack pointer at 0x100 inside a 256 KiB memory, so
//! a load or store with an offset lands inside it. Without that, an address computed from a zeroed register
//! faults and the row would be reporting the setup rather than the decoder.

use anyandroid_arm64::{Machine, Trap};
use std::io::{BufRead, Write};

fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: census <words>");
        return std::process::ExitCode::from(2);
    };
    let file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("census: cannot read {path}: {e}");
            return std::process::ExitCode::from(1);
        }
    };
    let mut out = std::io::stdout();
    let mut seen = 0usize;
    for line in std::io::BufReader::new(file).lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("census: cannot read {path}: {e}");
                return std::process::ExitCode::from(1);
            }
        };
        let mut fields = line.split_whitespace();
        let Some(word) = fields.next() else { continue };
        let mnemonic = fields.next().unwrap_or("?");
        let Ok(word) = u32::from_str_radix(word.trim_start_matches("0x"), 16) else {
            eprintln!("census: {word} is not a hex word");
            return std::process::ExitCode::from(1);
        };
        let mut mem = vec![0u8; 0x40000];
        mem[0..4].copy_from_slice(&word.to_le_bytes());
        let mut machine = Machine::new(mem);
        machine.x.fill(0x100);
        machine.sp = 0x100;
        let class = match machine.step() {
            Ok(()) => "EXECUTED",
            Err(Trap::Unimplemented { .. }) => "REFUSED",
            Err(Trap::Fault { .. }) => "FAULTED",
            Err(Trap::Runaway { .. }) => "RUNAWAY",
        };
        seen += 1;
        if writeln!(out, "{class} 0x{word:08x} {mnemonic}").is_err() {
            return std::process::ExitCode::SUCCESS;
        }
    }
    if seen == 0 {
        eprintln!("census: {path} held no words");
        return std::process::ExitCode::from(1);
    }
    std::process::ExitCode::SUCCESS
}
