//! Run two compiled modules' global-dynamic TLS code as several threads over one shared memory image.
//!
//! usage: tlsdesc <blob-a> <blob-b> <syms-a> <syms-b> <count>
//!
//! Each module is a separately compiled object whose descriptor address, resolver address and module id are
//! laid out by `scripts/arm64-tlsdesc.py`. The resolver is this harness's: when a thread's program counter
//! reaches a module's resolver address, the harness reads the descriptor the guest passed in x0, takes the
//! module id from the descriptor's second word, and answers with the offset from this thread's thread pointer
//! to that module's block for this thread. That is the shape of a dynamic linker's answer, not a dynamic
//! linker: no loader ran, and the module table lives in this program.
//!
//! What the run reports: each task's thread pointer and return value, and the bytes of every block, so a
//! resolver that answered for the wrong module or the wrong thread would show up as a value in the wrong block.

use anyandroid_arm64::{Machine, Trap};
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

const MODULES: usize = 2;
const TEXTS: [u64; MODULES] = [0x0000, 0x1000];
const DESCS: [u64; MODULES] = [0x2000, 0x2020];
const RESOLVERS: [u64; MODULES] = [0x3000, 0x3008];
const FIRST_BLOCK: u64 = 0x4000;
const BLOCK_STRIDE: u64 = 0x100;
const MODULE_STRIDE: u64 = 0x40;
const BLOCK_LEN: usize = 0x20;
const FIRST_STACK: u64 = 0x6000;
const STACK_LEN: u64 = 0x100;
const IMAGE: usize = 0x8000;

fn read_syms(path: &str) -> Option<std::collections::HashMap<String, u64>> {
    let mut out = std::collections::HashMap::new();
    for line in std::fs::read_to_string(path).ok()?.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(name), Some(addr)) = (parts.next(), parts.next()) {
            if let Ok(v) = u64::from_str_radix(addr.trim_start_matches("0x"), 16) {
                out.insert(name.to_string(), v);
            }
        }
    }
    Some(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 6 {
        eprintln!("usage: tlsdesc <blob-a> <blob-b> <syms-a> <syms-b> <count>");
        return ExitCode::from(2);
    }
    let count: u64 = match args[5].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("arm64: count {} is not a number: {e}", args[5]);
            return ExitCode::from(1);
        }
    };
    let mut image = vec![0u8; IMAGE];
    let mut entries = Vec::new();
    for m in 0..MODULES {
        let blob = match std::fs::read(&args[1 + m * 2]) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("arm64: cannot read {}: {e}", args[1 + m * 2]);
                return ExitCode::from(1);
            }
        };
        let syms = match read_syms(&args[2 + m * 2]) {
            Some(s) => s,
            None => {
                eprintln!("arm64: cannot read {}", args[2 + m * 2]);
                return ExitCode::from(1);
            }
        };
        let probe = if m == 0 { "probe_a" } else { "probe_b" };
        let stop = if m == 0 { "stop_a" } else { "stop_b" };
        let (entry, stop_at) = match (syms.get(probe), syms.get(stop)) {
            (Some(e), Some(s)) => (*e, *s),
            _ => {
                eprintln!("arm64: module {m} has no {probe} or {stop} symbol");
                return ExitCode::from(1);
            }
        };
        let base = TEXTS[m] as usize;
        image[base..base + blob.len()].copy_from_slice(&blob);
        // The descriptor: the resolver's address, then the module id, which is what the resolver is handed.
        let desc = DESCS[m] as usize;
        image[desc..desc + 8].copy_from_slice(&RESOLVERS[m].to_le_bytes());
        image[desc + 8..desc + 16].copy_from_slice(&((m as u64) + 1).to_le_bytes());
        entries.push((entry, stop_at, TEXTS[m]));
    }

    let shared = Rc::new(RefCell::new(image));
    let gens = Machine::new_generations(shared.borrow().len());
    let mut tasks = Vec::new();
    for t in 0..count {
        for (m, (entry, stop_at, text)) in entries.iter().enumerate() {
            let (entry, stop_at, text) = (*entry, *stop_at, *text);
            let mut machine = Machine::sharing_with(shared.clone(), gens.clone());
            machine.tpidr_el0 = FIRST_BLOCK + t * BLOCK_STRIDE + (m as u64) * MODULE_STRIDE;
            // One stack per task, not per thread: two tasks of one thread share a thread pointer but must
            // not share a stack, or each one's saved link register lands where the other will read it.
            machine.sp = FIRST_STACK + (t * MODULES as u64 + m as u64) * STACK_LEN + STACK_LEN / 2;
            machine.pc = text + entry;
            machine.x[0] = 10 * t + (m as u64) + 1;
            machine.x[30] = text + stop_at;
            tasks.push((t as usize, m, text + stop_at, machine));
        }
    }

    let mut steps = 0usize;
    let mut served = 0usize;
    loop {
        let mut running = false;
        for (t, _m, stop, machine) in tasks.iter_mut() {
            if machine.pc == *stop {
                continue;
            }
            running = true;
            steps += 1;
            if steps > 100_000 {
                for (t, m, stop, machine) in tasks.iter() {
                    eprintln!(
                        "arm64: task {t} module {} is at {:#x} and stops at {stop:#x}",
                        m + 1,
                        machine.pc
                    );
                }
                eprintln!("arm64: the tasks did not stop within 100000 steps");
                return ExitCode::from(1);
            }
            let at_resolver = RESOLVERS.iter().position(|r| *r == machine.pc);
            if let Some(which) = at_resolver {
                // The resolver's argument is the descriptor's address; its answer is the offset from this
                // thread's thread pointer to the block the descriptor's module owns for this thread.
                let desc = machine.x[0];
                let module = {
                    let mem = shared.borrow();
                    let at = desc as usize + 8;
                    let mut v = 0u64;
                    for b in 0..8 {
                        v |= (mem[at + b] as u64) << (8 * b);
                    }
                    v
                };
                if module != (which as u64) + 1 {
                    eprintln!(
                        "arm64: resolver {} was asked for module {module}, so the descriptor is wrong",
                        which
                    );
                    return ExitCode::from(1);
                }
                let block = FIRST_BLOCK + (*t as u64) * BLOCK_STRIDE + which as u64 * MODULE_STRIDE;
                machine.x[0] = block.wrapping_sub(machine.tpidr_el0);
                // The call left its own return address in the link register; the resolver returns there, not
                // to the address the task was told to stop at.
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
        if !running {
            break;
        }
    }

    println!("threads {count} modules {MODULES} resolvers {served}");
    for (t, m, _stop, machine) in tasks.iter() {
        println!(
            "task {t} {} tpidr {:016x} ret {:016x}",
            m + 1,
            machine.tpidr_el0,
            machine.x[0]
        );
    }
    let mem = shared.borrow();
    for t in 0..count {
        for m in 0..MODULES {
            let at = (FIRST_BLOCK + t * BLOCK_STRIDE + (m as u64) * MODULE_STRIDE) as usize;
            let mut line = format!("block {t} {}", m + 1);
            for k in 0..(BLOCK_LEN / 8) {
                let mut word = 0u64;
                for b in 0..8 {
                    word |= (mem[at + k * 8 + b] as u64) << (8 * b);
                }
                line.push_str(&format!(" {word:016x}"));
            }
            println!("{line}");
        }
    }
    ExitCode::SUCCESS
}
