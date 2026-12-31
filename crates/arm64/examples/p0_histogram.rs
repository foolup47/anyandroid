//! What P0 actually executes, form by form, and what the reference can decode (docs/DECISIONS.md entry 694).
//!
//! usage: p0_histogram <image> <entry-hex> <stop-hex> [x0 x1 x2 x3 x4] [--sp <hex>]
//!        p0_histogram --word <hex>
//!
//! The object histogram ranks the object by how often a word appears in it. That is a claim about bytes, and entry 693
//! measured what it is worth: 79.431% of the object by word frequency is 9.30% of the instructions this benchmark runs.
//! This example measures the benchmark instead. It steps the interpreter over the P0 case once, records every executed
//! address, and then asks the translator about the word at each of those addresses, one instruction at a time, so the
//! counts below are the executed instruction stream and not a scan of anything.
//!
//! Three numbers the next cuts need and cannot get from the object: the instruction count of one iteration, the forms
//! that count is made of ranked by executed instructions, and how many distinct blocks the translated path is asked for.
//! The translated path is run here too, once, so the row can assert that both engines execute the same number of
//! instructions - a histogram of a path the translator does not run would be a measurement of the wrong thing.
//!
//! `--word <hex>` is the other question entry 694 asks: the interpreter refused the instruction at the address the pair's
//! trap named while the oracle executed it, so the interpreter's own decode of that word is asked directly, with operands
//! that cannot fault, and reported beside what the table and the translator say about the same word.
use anyandroid_arm64::block::{build, BuildError, Translator, COVERED};
use anyandroid_arm64::Machine;
use std::process::ExitCode;

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

/// The form the table names for a word, if any. The first match in table order, which is the order `translate` reads.
fn form_of(word: u32) -> Option<&'static str> {
    COVERED
        .iter()
        .find(|(_, mask, value, _)| word & mask == *value)
        .map(|(name, _, _, _)| *name)
}

/// Whether one instruction translates, and why not when it does not. `PastEnd` is `build` saying it accepted the one
/// instruction it was allowed and went looking for a second, so it is an acceptance here (docs/DECISIONS.md entry 652).
fn verdict(mem: &[u8], pc: u64) -> Result<(), (&'static str, u32)> {
    match build(mem, pc, 1) {
        Ok(_) => Ok(()),
        Err(BuildError::PastEnd { .. }) => Ok(()),
        Err(BuildError::Unsupported { word, .. }) => Err(("unsupported", word)),
        Err(BuildError::StackPointer { word, .. }) => Err(("stack pointer", word)),
        Err(BuildError::HostFeature { feature }) => panic!("this host lacks {feature}"),
    }
}

fn word_at(mem: &[u8], pc: u64) -> u32 {
    let at = pc as usize;
    if at + 4 > mem.len() {
        return 0;
    }
    u32::from_le_bytes([mem[at], mem[at + 1], mem[at + 2], mem[at + 3]])
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--word" {
        let Some(word) = hex(&args[2]) else {
            eprintln!("p0_histogram: --word needs a hex value");
            return ExitCode::from(2);
        };
        let word = word as u32;
        // A page of zeroed memory with the word at 0x100 and x12 pointing at writable memory inside it, so a store form
        // has somewhere to write: the question is whether the decoder takes the word, and an operand fault would answer a
        // different one.
        let mut mem = vec![0u8; 0x1000];
        mem[0x100..0x104].copy_from_slice(&word.to_le_bytes());
        let mut m = Machine::new(mem);
        m.pc = 0x100;
        m.sp = 0x800;
        m.x[12] = 0x400;
        m.x[6] = 0x11;
        m.x[7] = 0x22;
        let interp = match m.step() {
            Ok(()) => "executed".to_string(),
            Err(trap) => format!("refused {trap:?}"),
        };
        println!("p0h word 0x{word:08x} interpreter {interp}");
        let mut probe = vec![0u8; 0x1000];
        probe[0x100..0x104].copy_from_slice(&word.to_le_bytes());
        let translated = match verdict(&probe, 0x100) {
            Ok(()) => "translates".to_string(),
            Err((why, _)) => format!("refused {why}"),
        };
        let form = form_of(word).unwrap_or("none");
        println!("p0h word 0x{word:08x} translator {translated}");
        println!("p0h word 0x{word:08x} form {form}");
        return ExitCode::SUCCESS;
    }
    if args.len() < 4 {
        eprintln!("usage: p0_histogram <image> <entry-hex> <stop-hex> [x0..x4] [--sp <hex>] | --word <hex>");
        return ExitCode::from(2);
    }
    let image = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("p0_histogram: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let (Some(entry), Some(stop)) = (hex(&args[2]), hex(&args[3])) else {
        eprintln!("p0_histogram: entry and stop must be hex");
        return ExitCode::from(2);
    };
    let mut regs = [0u64; 5];
    let mut sp: u64 = (image.len() as u64) & !0xf;
    let mut i = 4;
    while i < args.len() {
        if args[i] == "--sp" {
            let Some(v) = args.get(i + 1).and_then(|s| hex(s)) else {
                eprintln!("p0_histogram: --sp needs a hex value");
                return ExitCode::from(2);
            };
            sp = v;
            i += 2;
            continue;
        }
        match hex(&args[i]) {
            Some(v) if (i - 4) < 5 => regs[i - 4] = v,
            _ => {
                eprintln!("p0_histogram: argument {} is not hex", args[i]);
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let mut m = Machine::new(image);
    let len = m.mem.borrow().len();
    let mem_ptr = m.mem.borrow_mut().as_mut_ptr();

    // The executed path, one iteration, as the interpreter takes it. The addresses are kept in order because the ranking
    // below is over instructions executed, and a word executed ten times is ten instructions.
    m.pc = entry;
    m.sp = sp;
    m.x = [0; 31];
    for (k, v) in regs.iter().enumerate() {
        m.x[k] = *v;
    }
    m.x[30] = stop;
    let mut pcs: Vec<u64> = Vec::new();
    while m.pc != stop {
        if pcs.len() >= 50_000_000 {
            eprintln!("p0_histogram: runaway at pc=0x{:x}", m.pc);
            return ExitCode::from(1);
        }
        let at = m.pc;
        if let Err(trap) = m.step() {
            eprintln!("p0_histogram: trap at pc=0x{:x}: {trap:?}", at);
            return ExitCode::from(1);
        }
        pcs.push(at);
    }
    let instructions = pcs.len() as u64;

    let mem = unsafe { std::slice::from_raw_parts(mem_ptr, len) };
    let mut translated: u64 = 0;
    let mut refused: u64 = 0;
    let mut refusals: std::collections::BTreeMap<(&'static str, u32), u64> = Default::default();
    // Form counts over the executed stream, keyed by (form name, whether the translator takes it).
    let mut forms: std::collections::BTreeMap<(&'static str, bool), u64> = Default::default();
    for pc in &pcs {
        let word = word_at(mem, *pc);
        let name = form_of(word).unwrap_or("none");
        match verdict(mem, *pc) {
            Ok(()) => {
                translated += 1;
                *forms.entry((name, true)).or_insert(0) += 1;
            }
            Err((why, word)) => {
                refused += 1;
                *forms.entry((name, false)).or_insert(0) += 1;
                *refusals.entry((why, word)).or_insert(0) += 1;
            }
        }
    }

    // The translated path, one iteration, so the row can compare the two engines' instruction counts.
    let mut t = Translator::new(24);
    let gens = vec![0u64; len / anyandroid_arm64::GRANULE as usize + 1];
    let mut starts: std::collections::BTreeSet<u64> = Default::default();
    let mut block_executions: u64 = 0;
    let mut path_instructions: u64 = 0;
    let mut path_translated: u64 = 0;
    let mut path_fell_back: u64 = 0;
    m.pc = entry;
    m.sp = sp;
    m.x = [0; 31];
    for (k, v) in regs.iter().enumerate() {
        m.x[k] = *v;
    }
    m.x[30] = stop;
    while m.pc != stop {
        if path_instructions >= 50_000_000 {
            eprintln!(
                "p0_histogram: runaway on the translated path at pc=0x{:x}",
                m.pc
            );
            return ExitCode::from(1);
        }
        let mem = unsafe { std::slice::from_raw_parts(mem_ptr, len) };
        let at = m.pc;
        starts.insert(at);
        let built = t.block_at(mem, at, |g| gens[(g / anyandroid_arm64::GRANULE) as usize]);
        match built {
            Ok(block) => {
                let insns = block.insns as u64;
                let mut ctx = anyandroid_arm64::block::Ctx {
                    x: [0; 32],
                    nzcv: m.nzcv as u64,
                    mem: mem_ptr,
                    mem_len: mem.len() as u64,
                    ..anyandroid_arm64::block::Ctx::default()
                };
                ctx.x[..31].copy_from_slice(&m.x);
                // x[31] is the stack pointer's slot in the context (CTX_SP = CTX_X + 31 * 8), and the interpreter keeps its
                // stack pointer in a field of its own: a translated path that copies x0..x30 and leaves the slot zero runs every
                // SP-relative access at address 0. That was invisible while a block that touched SP was refused, and a prefix block
                // that ends at the refusal runs it (docs/DECISIONS.md entry 695).
                ctx.x[31] = m.sp;
                let next = match block.run(&mut ctx) {
                    anyandroid_arm64::block::Ended::Next(pc) => pc,
                    anyandroid_arm64::block::Ended::Fault => {
                        eprintln!(
                            "p0_histogram: the translated block faulted at pc=0x{:x} addr=0x{:x} len={}",
                            ctx.fault_pc, ctx.fault_addr, ctx.fault_len
                        );
                        return ExitCode::from(1);
                    }
                };
                m.x.copy_from_slice(&ctx.x[..31]);
                m.sp = ctx.x[31];
                m.nzcv = (ctx.nzcv & 0xf) as u8;
                path_instructions += insns;
                path_translated += insns;
                block_executions += 1;
                m.pc = if next == anyandroid_arm64::block::STOP {
                    m.x[30]
                } else {
                    next
                };
            }
            Err(_) => {
                if let Err(trap) = m.step() {
                    eprintln!("p0_histogram: trap at pc=0x{:x}: {trap:?}", m.pc);
                    return ExitCode::from(1);
                }
                path_instructions += 1;
                path_fell_back += 1;
            }
        }
    }

    println!("p0h instructions {instructions}");
    println!("p0h translated {translated}");
    println!("p0h refused {refused}");
    println!("p0h translated_path_instructions {path_instructions}");
    println!("p0h path_translated {path_translated}");
    println!("p0h path_fell_back {path_fell_back}");
    println!("p0h block_executions {block_executions}");
    println!("p0h distinct_blocks {}", starts.len());
    println!("p0h forms_table {}", COVERED.len());
    println!("p0h forms_executed {}", forms.len());

    // Ranked by executed instructions, largest first; ties by name so the order is the same on every host.
    let mut ranked: Vec<((&'static str, bool), u64)> =
        forms.iter().map(|(k, v)| (*k, *v)).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0 .0.cmp(b.0 .0)));
    let mut top10: u64 = 0;
    for (i, ((name, takes), count)) in ranked.iter().enumerate() {
        println!(
            "p0h form {} {name} {}",
            count,
            if *takes { "translates" } else { "refused" }
        );
        if i < 10 {
            top10 += *count;
        }
    }
    let percent = if instructions > 0 {
        100.0 * top10 as f64 / instructions as f64
    } else {
        0.0
    };
    println!("p0h top10 {top10} {percent:.3}");

    // The refusals themselves, by word, so the next ranking has the words in it and not only the form names.
    let mut refused_rows: Vec<((&'static str, u32), u64)> =
        refusals.iter().map(|(k, v)| (*k, *v)).collect();
    refused_rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0 .1.cmp(&b.0 .1)));
    for ((why, word), count) in refused_rows.iter().take(10) {
        println!("p0h refusal {count} 0x{word:08x} {why}");
    }
    ExitCode::SUCCESS
}
