//! Run a hand-written TLSGD fixture: the classic general-dynamic pair and a call to `__tls_get_addr`.
//!
//! usage: tlsgd <blob> <base-hex> <symbols> <seed>
//!
//! The guest builds the address of a two-word TLS index (module id, offset in that module's block) and calls
//! `__tls_get_addr`. The resolver is this harness's: when the program counter reaches the address the call was
//! relocated to, the harness reads the index the guest passed in x0, checks the module it names, and answers
//! with this thread's block for that module plus the offset. That is the shape of a dynamic linker's answer and
//! not a dynamic linker: no loader ran, and the module table is this program's.
//!
//! What the run reports: the seed, the function's return value, and the variable's bytes read straight out of
//! the thread's block at the offset the index names.

use anyandroid_arm64::{Machine, Trap};
use std::process::ExitCode;

const RESOLVER: u64 = 0x3000;
const TPIDR: u64 = 0x1000;
const SP: u64 = 0x1800;

/// Read a word out of the guest's memory, which the machine keeps in a shared image.
fn read(machine: &Machine, addr: u64, len: usize) -> u64 {
    let mem = machine.mem.borrow();
    let mut v = 0u64;
    for i in 0..len {
        v |= (mem[addr as usize + i] as u64) << (8 * i);
    }
    v
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: tlsgd <blob> <base-hex> <symbols> <seed>");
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
    let (entry, stop) = match (syms.get("tlsgd_probe"), syms.get("stop_point")) {
        (Some(e), Some(s)) => (*e, *s),
        _ => {
            eprintln!("arm64: the fixture has no tlsgd_probe or stop_point symbol");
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
    machine.pc = base + entry;
    machine.sp = SP;
    machine.tpidr_el0 = TPIDR;
    machine.x[0] = seed;
    machine.x[30] = base + stop;

    let mut steps = 0usize;
    let mut served = 0usize;
    let mut offset_used = 0u64;
    while machine.pc != base + stop {
        steps += 1;
        if steps > 100_000 {
            eprintln!("arm64: the run did not return within 100000 steps");
            return ExitCode::from(1);
        }
        if machine.pc == RESOLVER {
            let index = machine.x[0];
            let module = read(&machine, index, 8);
            let offset = read(&machine, index + 8, 8);
            if module != 1 {
                eprintln!("arm64: the resolver was asked for module {module}, and this run has only module 1");
                return ExitCode::from(1);
            }
            offset_used = offset;
            machine.x[0] = machine.tpidr_el0.wrapping_add(offset);
            machine.pc = machine.x[30];
            served += 1;
            continue;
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

    let var = read(&machine, machine.tpidr_el0 + offset_used, 8);
    println!(
        "probe seed {seed} resolver {served} offset {offset_used:#x} ret {:016x} var {var:016x}",
        machine.x[0]
    );
    ExitCode::SUCCESS
}
