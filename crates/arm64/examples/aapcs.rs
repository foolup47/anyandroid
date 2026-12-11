//! Run one compiled function with one argument and report what it returned.
//!
//! usage: aapcs <blob> <base-hex> <symbols> <seed>
//!
//! The function is reached the way a caller reaches it: an argument in x0, a stack pointer, and a return
//! address. What the run reports is the value in x0 when the function returns.

use anyandroid_arm64::{Machine, Trap};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: aapcs <blob> <base-hex> <symbols> <seed>");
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
    let seed: u64 = match args[4].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("arm64: seed {} is not a number: {e}", args[4]);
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
    }
    let (entry, stop) = match (syms.get("probe"), syms.get("stop_point")) {
        (Some(e), Some(s)) => (*e, *s),
        _ => {
            eprintln!("arm64: the fixture has no probe or stop_point symbol");
            return ExitCode::from(1);
        }
    };
    if base + stop == 0 {
        eprintln!("arm64: the stop label is at address 0, so the run could not start");
        return ExitCode::from(1);
    }

    let mut image = vec![0u8; 0x4000];
    let end = base as usize + blob.len();
    if end > image.len() {
        image.resize(end, 0);
    }
    image[base as usize..end].copy_from_slice(&blob);

    let mut machine = Machine::new(image);
    machine.pc = base + entry;
    machine.sp = 0x3000;
    machine.x[0] = seed;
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
    println!("probe seed {seed} ret {:016x}", machine.x[0]);
    ExitCode::SUCCESS
}
