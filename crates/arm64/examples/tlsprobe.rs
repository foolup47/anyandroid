//! Run a compiled `__thread` function as several threads over one shared memory image.
//!
//! usage: tlsprobe <blob> <base-hex> <symbols> <count>
//!
//! The blob is a compiled program whose TLS offsets have already been resolved, so the only thing it needs
//! from the machine is the thread pointer and a stack. Each thread gets its own thread pointer, its own stack
//! and its own argument, all over one shared image; the harness steps them round-robin one instruction at a
//! time, so nothing runs concurrently and the shared bytes are what the threads have in common.
//!
//! What the run reports: each thread's thread pointer, stack pointer and return value, and the bytes of that
//! thread's own TLS block. A machine that shared one thread pointer between threads would put every thread's
//! variables in the first block and the later blocks would stay zero.

use anyandroid_arm64::{Machine, Trap};
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

const BLOCK: u64 = 0x40;
const BLOCK_LEN: usize = 0x30;
const FIRST_BLOCK: u64 = 0x1000;
const FIRST_STACK: u64 = 0x1800;
const STACK_LEN: u64 = 0x100;
const IMAGE: usize = 0x2000;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: tlsprobe <blob> <base-hex> <symbols> <count>");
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
    let count: u64 = match args[4].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("arm64: count {} is not a number: {e}", args[4]);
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
    let (entry, stop) = match (syms.get("tls_probe"), syms.get("tls_stop")) {
        (Some(b), Some(s)) => (*b, *s),
        _ => {
            eprintln!("arm64: the fixture has no tls_probe or tls_stop symbol");
            return ExitCode::from(1);
        }
    };

    let mut image = vec![0u8; IMAGE];
    let end = base as usize + blob.len();
    if end > image.len() {
        image.resize(end, 0);
    }
    image[base as usize..end].copy_from_slice(&blob);
    let shared = Rc::new(RefCell::new(image));
    let gens = Machine::new_generations(shared.borrow().len());

    let mut threads = Vec::new();
    for i in 0..count {
        let mut m = Machine::sharing_with(shared.clone(), gens.clone());
        m.tpidr_el0 = FIRST_BLOCK + i * BLOCK;
        m.sp = FIRST_STACK + i * STACK_LEN + STACK_LEN / 2;
        m.pc = entry;
        m.x[0] = 5 + 5 * i;
        m.x[30] = stop;
        threads.push(m);
    }

    let mut steps = 0usize;
    loop {
        let mut running = false;
        for m in threads.iter_mut() {
            if m.pc == stop {
                continue;
            }
            running = true;
            steps += 1;
            if steps > 100_000 {
                eprintln!("arm64: the threads did not stop within 100000 steps");
                return ExitCode::from(1);
            }
            if let Err(t) = m.step() {
                match t {
                    Trap::Unimplemented { pc, word } => {
                        eprintln!("TRAP thread at {pc:#x}: word {word:#08x} is not implemented");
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

    println!("threads {count} entry tls_probe");
    for (i, m) in threads.iter().enumerate() {
        println!(
            "thread {i} tpidr {:016x} sp {:016x} ret {:016x}",
            m.tpidr_el0, m.sp, m.x[0]
        );
    }
    let mem = shared.borrow();
    for i in 0..count {
        let at = (FIRST_BLOCK + i * BLOCK) as usize;
        let mut line = format!("block {i}");
        for k in 0..(BLOCK_LEN / 8) {
            let mut word = 0u64;
            for b in 0..8 {
                word |= (mem[at + k * 8 + b] as u64) << (8 * b);
            }
            line.push_str(&format!(" {word:016x}"));
        }
        println!("{line}");
    }
    ExitCode::SUCCESS
}
