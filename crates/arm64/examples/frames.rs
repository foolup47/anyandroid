//! Run a fixture that builds a frame chain, then walk the chain and print what it recovers.
//!
//! usage: frames <blob> <base-hex> <symbols>
//!
//! The walk is the frame-pointer one: from a frame pointer, the return address is the second word of the frame
//! record, the stack pointer the frame was entered with is the record's address plus sixteen, and the previous
//! frame pointer is the record's first word. It reads only the guest's memory and does no arithmetic on the
//! program counter beyond what the record holds, which is what makes the recovered values checkable against the
//! fixture's own addresses.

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
        eprintln!("usage: frames <blob> <base-hex> <symbols>");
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
    let (entry, stop, saved_fp) = match (
        syms.get("entry"),
        syms.get("stop_point"),
        syms.get("saved_fp"),
    ) {
        (Some(e), Some(s), Some(f)) => (*e, *s, *f),
        _ => {
            eprintln!("arm64: the fixture has no entry, stop_point or saved_fp symbol");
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

    // The chain the guest built, walked from the frame pointer the innermost frame stored.
    let mut fp = match read(&machine, base + saved_fp) {
        Some(v) => v,
        None => {
            eprintln!("arm64: the fixture stored no frame pointer");
            return ExitCode::from(1);
        }
    };
    println!("run {steps} steps, saved frame pointer {fp:#x}");
    let mut frames = 0;
    while fp != 0 && frames < 32 {
        let (previous, pc) = match (read(&machine, fp), read(&machine, fp + 8)) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                eprintln!("arm64: frame {frames} at {fp:#x} is outside the image");
                return ExitCode::from(1);
            }
        };
        println!("frame {frames} pc {pc:#x} sp {:#x}", fp + 16);
        frames += 1;
        fp = previous;
    }
    println!("frames {frames} chain ends at {fp:#x}");
    ExitCode::SUCCESS
}
