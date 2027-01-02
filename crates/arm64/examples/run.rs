//! Run one case at a time through the interpreter in `anyandroid-arm64`, and print what the oracle
//! prints: the eight registers the case returns in, and the condition flags.
//!
//! usage: run [--lanes] <blob> <base-hex> <symbols>
//!
//! `--lanes` prints FPSR and the 32 vector registers after the flags. It is off by default because a fixture's golden is
//! the record of what its row printed, and the sweep is the one row that compares a lane: it is the row whose subject is
//! a register field set to 31, so it asks for the wider line and every other rung keeps the record it has
//! (docs/DECISIONS.md entry 903).
//!
//! `symbols` is one `name address` pair per line, as `llvm-nm` prints them; the `in` symbol names
//! the eight inputs, so the fixture's own table is what both runners start from.

use anyandroid_arm64::{Machine, Trap};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut argv: Vec<String> = std::env::args().collect();
    let lanes = argv.iter().any(|a| a == "--lanes");
    argv.retain(|a| a != "--lanes");
    let args = argv;
    if args.len() < 4 {
        eprintln!("usage: run [--lanes] <blob> <base-hex> <symbols>");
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
    let table = match std::fs::read_to_string(&args[3]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("arm64: cannot read {}: {e}", args[3]);
            return ExitCode::from(1);
        }
    };

    // The inputs, read out of the fixture's own table in the blob.
    let mut symbols: Vec<(String, u64)> = Vec::new();
    for line in table.lines() {
        // `llvm-nm` prints `address type name`; a two-field line is `name address`.
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (name, addr) = match fields.len() {
            0..=1 => continue,
            2 => (fields[0], fields[1]),
            _ => (fields[2], fields[0]),
        };
        match u64::from_str_radix(addr.trim_start_matches("0x"), 16) {
            Ok(a) => symbols.push((name.to_string(), a)),
            Err(e) => {
                eprintln!("arm64: {name}: address {addr} is not hex: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let Some((_, inputs_at)) = symbols.iter().find(|(n, _)| n == "in") else {
        eprintln!("arm64: no `in` symbol, so the inputs are unknown");
        return ExitCode::from(1);
    };
    let mut inputs = [0u64; 8];
    let at = (*inputs_at - base) as usize;
    if at + 64 > blob.len() {
        eprintln!("arm64: the input table at 0x{inputs_at:x} is outside the blob");
        return ExitCode::from(1);
    }
    for (i, slot) in inputs.iter_mut().enumerate() {
        let mut w = [0u8; 8];
        w.copy_from_slice(&blob[at + i * 8..at + i * 8 + 8]);
        *slot = u64::from_le_bytes(w);
    }

    const STOP: u64 = 0xdead_beef_dead_beef;
    /// The stack pointer both runners start a case at: the same value scripts/arm64-oracle.py writes into
    /// UC_ARM64_REG_SP. It is above every mapping either runner makes, so a case that adjusts and reads SP never touches
    /// unmapped memory. Without it the two disagreed - Unicorn at 0x2d88 and this runner at 0 - and no case noticed
    /// because none read SP (docs/DECISIONS.md entry 626).
    const STACK_POINTER: u64 = 0x1_0000_0000;
    //// The image the cases run in, padded to a page like a real mapping. scripts/arm64-oracle.py maps
    //// `(len(blob) + 0xFFF) & ~0xFFF` bytes, so an address in the last partial page is mapped there and was not here: the
    //// sweep's `str s0, [sp]` case puts the stack at 0xac120 in an image 0xac020 bytes long, the oracle stored and this
    //// runner faulted, and the two engines disagreed about a page rather than about the instruction (docs/DECISIONS.md
    //// entry 933). Padding here rather than in `Machine` keeps the interpreter's own model exactly the image it is given.
    let mut mapped = blob.clone();
    mapped.resize((blob.len() + 0xFFF) & !0xFFF, 0);

    let mut failed = false;
    for (name, addr) in symbols.iter().filter(|(n, _)| n.starts_with("case_")) {
        let mut m = Machine::new(mapped.clone());
        m.pc = *addr;
        m.x[..8].copy_from_slice(&inputs);
        m.x[30] = STOP;
        m.sp = STACK_POINTER;
        match m.run(STOP, 10_000) {
            Ok(()) => {
                let mut line = name.to_string();
                for v in &m.x[..8] {
                    line.push_str(&format!(" {v:016x}"));
                }
                line.push_str(&format!(" nzcv={:x}", m.nzcv));
                if lanes {
                    // The floating point status and the 32 vector registers, so a case that leaves a lane behind is
                    // compared rather than assumed: the sweep used to read eight general registers and nzcv, and an FP
                    // form swept through it measured no lane at all (docs/DECISIONS.md entry 903). The oracle prints
                    // these in the same order and the same width under its own `--lanes`, because the two lines are
                    // compared byte for byte.
                    line.push_str(&format!(" fpsr={:x}", m.fpsr));
                    for v in &m.v {
                        line.push_str(&format!(" {v:032x}"));
                    }
                }
                println!("{line}");
            }
            Err(trap) => {
                match trap {
                    Trap::Unimplemented { pc, word } => {
                        println!("{name} TRAP unimplemented pc=0x{pc:x} word=0x{word:08x}")
                    }
                    Trap::Runaway { pc, steps } => {
                        println!("{name} TRAP runaway pc=0x{pc:x} steps={steps}")
                    }
                    Trap::Fault { pc, addr, len } => {
                        println!("{name} TRAP fault pc=0x{pc:x} addr=0x{addr:x} len={len}")
                    }
                }
                failed = true;
            }
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
