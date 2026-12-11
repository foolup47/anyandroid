//! Run a fixture that records its own state mid-call, and print what it recorded.
//!
//! usage: savedstate <blob> <base-hex> <symbols>
//!
//! The fixture stores its stack pointer, its link register and the frame pointer it was entered with in a data
//! slot while it is inside a call. This runs the fixture and prints that triple, plus the address the fixture was
//! executing when it recorded them, which is what an unwinder would be given.

use anyandroid_arm64::{Machine, Trap};
use std::process::ExitCode;

const SP: u64 = 0x3000;

fn read(machine: &Machine, addr: u64) -> Option<u64> {
    let mem = machine.mem.borrow();
    let at = addr as usize;
    let slice = mem.get(at..at + 8)?;
    let mut value = [0u8; 8];
    value.copy_from_slice(slice);
    Some(u64::from_le_bytes(value))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: savedstate <blob> <base-hex> <symbols>");
        return ExitCode::from(2);
    }
    let blob = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("arm64: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let base = match u64::from_str_radix(args[2].trim_start_matches("0x"), 16) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("arm64: base {} is not hex: {e}", args[2]);
            return ExitCode::from(1);
        }
    };
    let mut syms = std::collections::HashMap::new();
    match std::fs::read_to_string(&args[3]) {
        Ok(text) => {
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                if let (Some(name), Some(addr)) = (parts.next(), parts.next()) {
                    if let Ok(v) = u64::from_str_radix(addr.trim_start_matches("0x"), 16) {
                        syms.insert(name.to_string(), v);
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("arm64: cannot read {}: {e}", args[3]);
            return ExitCode::from(1);
        }
    };
    let (entry, stop, saved) = match (syms.get("outer"), syms.get("stop_point"), syms.get("saved"))
    {
        (Some(e), Some(s), Some(f)) => (*e, *s, *f),
        _ => {
            eprintln!("arm64: the fixture has no outer, stop_point or saved symbol");
            return ExitCode::from(1);
        }
    };

    let mut image = vec![0u8; 0x8000];
    let end = base as usize + blob.len();
    if end > image.len() {
        image.resize(end, 0);
    }
    image[base as usize..end].copy_from_slice(&blob);
    let mut machine = Machine::new(image);
    machine.pc = base + entry;
    machine.sp = SP;
    machine.x[30] = base + stop;
    let mut steps = 0usize;
    while machine.pc != base + stop {
        steps += 1;
        if steps > 100_000 {
            eprintln!("arm64: the run did not return within 100000 steps");
            return ExitCode::from(1);
        }
        if let Err(trap) = machine.step() {
            match trap {
                Trap::Unimplemented { pc, word } => {
                    eprintln!("TRAP at {pc:#x}: word {word:#08x} is not implemented");
                }
                other => eprintln!("TRAP {other:?}"),
            }
            return ExitCode::from(1);
        }
    }
    let sp = read(&machine, base + saved).unwrap_or(0);
    let lr = read(&machine, base + saved + 8).unwrap_or(0);
    let fp = read(&machine, base + saved + 16).unwrap_or(0);
    println!("run {steps} steps");
    println!("saved sp {sp:#x} lr {lr:#x} fp {fp:#x}");
    // The stack the frames live on, so an unwinder outside this program can read what the rules point at.
    for at in (0x2fc0u64..0x3000).step_by(8) {
        println!("stack {at:#x} {:016x}", read(&machine, at).unwrap_or(0));
    }
    ExitCode::SUCCESS
}
