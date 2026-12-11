//! Run a guest function whose call crosses a thunk: the harness answers it by calling back into guest code.
//!
//! usage: thunk <blob> <base-hex> <symbols> <seed>
//!
//! The harness services the call at `thunk_call` the way a host boundary would: it pushes the guest's return
//! address, runs `callee` with an argument of its own, waits for that nested call to come back, and then lets the
//! guest continue. What the run reports is the value the guest returned and the number of times the boundary was
//! crossed, so a resume at the wrong address shows up as a wrong value rather than as a silent pass.

use anyandroid_arm64::{Machine, Trap};
use std::process::ExitCode;

const CALLBACK_ARG: u64 = 100;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: thunk <blob> <base-hex> <symbols> <seed>");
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
    };
    let at = |name: &str| -> Option<u64> { syms.get(name).map(|v| base + *v) };
    let (entry, stop, thunk, callee) = match (
        at("probe"),
        at("stop_point"),
        at("thunk_call"),
        at("callee"),
    ) {
        (Some(e), Some(s), Some(t), Some(c)) => (e, s, t, c),
        _ => {
            eprintln!("arm64: the fixture is missing probe, stop_point, thunk_call or callee");
            return ExitCode::from(1);
        }
    };

    let mut image = vec![0u8; 0x4000];
    let end = base as usize + blob.len();
    if end > image.len() {
        image.resize(end, 0);
    }
    image[base as usize..end].copy_from_slice(&blob);

    let mut machine = Machine::new(image);
    machine.pc = entry;
    machine.sp = 0x3000;
    machine.x[0] = seed;
    machine.x[30] = stop;

    let mut steps = 0usize;
    let mut crossed = 0usize;
    // The guest's own return address for the call it made across the boundary, kept here because the nested
    // call uses the same link register.
    let mut resume: Option<u64> = None;
    while machine.pc != stop {
        steps += 1;
        if steps > 100_000 {
            eprintln!("arm64: the run did not return within 100000 steps");
            return ExitCode::from(1);
        }
        if machine.pc == thunk && resume.is_none() {
            crossed += 1;
            resume = Some(machine.x[30]);
            // The boundary calls back into guest code, with its own argument, and the nested call returns here.
            machine.pc = callee;
            machine.x[0] = CALLBACK_ARG;
            continue;
        }
        if resume == Some(machine.pc) {
            // The nested call has come back: the boundary is done and the guest continues after its call.
            resume = None;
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
    println!(
        "probe seed {seed} crossed {crossed} ret {:016x}",
        machine.x[0]
    );
    ExitCode::SUCCESS
}
