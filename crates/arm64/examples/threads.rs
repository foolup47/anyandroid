//! Run one guest body as several threads over a single shared memory image.
//!
//! usage: threads <blob> <base-hex> <symbols> <count>
//!
//! Each thread gets its own registers and its own thread pointer, and they all read and write the same bytes.
//! The threads are interleaved one instruction at a time, in order, so a thread that read a value another
//! thread wrote sees that value; nothing here runs concurrently, and no guest instruction is atomic because of
//! it. What the run reports is the registers each thread left and the shared region they wrote.

use anyandroid_arm64::{Machine, Trap};
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

const BLOCK: u64 = 0x20;
const FIRST_BLOCK: u64 = 0x1000;
const REGION: u64 = 0x1000;
const REGION_LEN: usize = 0x100;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: threads <blob> <base-hex> <symbols> <count>");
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
    let (body, stop) = match (syms.get("thread_body"), syms.get("stop_point")) {
        (Some(b), Some(s)) => (*b, *s),
        _ => {
            eprintln!("arm64: the fixture has no thread_body or stop_point symbol");
            return ExitCode::from(1);
        }
    };

    let mut image = vec![0u8; (REGION + REGION_LEN as u64) as usize];
    let end = base as usize + blob.len();
    if end > image.len() {
        image.resize(end, 0);
    }
    image[base as usize..end].copy_from_slice(&blob);

    // The seeded word is the host's per-thread datum: it is written before the thread runs, at an address
    // only that thread's pointer reaches, so a thread that read the wrong block would report the wrong one.
    for i in 0..count {
        let at = (FIRST_BLOCK + i * BLOCK + 0x10) as usize;
        image[at..at + 8].copy_from_slice(&(0xa0u64 + i).to_le_bytes());
    }
    let shared = Rc::new(RefCell::new(image));
    // One generation table per image, so a store by one thread invalidates another's claim on the same
    // granule (docs/DECISIONS.md entry 263).
    let gens = Machine::new_generations(shared.borrow().len());

    let mut threads = Vec::new();
    for i in 0..count {
        let mut m = Machine::sharing_with(shared.clone(), gens.clone());
        m.tpidr_el0 = FIRST_BLOCK + i * BLOCK;
        m.pc = body;
        m.x[10] = 0x1000 + i;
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

    println!("threads {count}");
    for (i, m) in threads.iter().enumerate() {
        println!(
            "thread {i} tpidr {:016x} x0 {:016x} x1 {:016x} x2 {:016x} x3 {:016x}",
            m.tpidr_el0, m.x[0], m.x[1], m.x[2], m.x[3]
        );
    }
    let mem = shared.borrow();
    let mut line = format!("region {REGION:016x}");
    for k in 0..(REGION_LEN / 8) {
        let at = REGION as usize + k * 8;
        let mut word = 0u64;
        for b in 0..8 {
            word |= (mem[at + b] as u64) << (8 * b);
        }
        line.push_str(&format!(" {word:016x}"));
    }
    println!("{line}");
    ExitCode::SUCCESS
}
