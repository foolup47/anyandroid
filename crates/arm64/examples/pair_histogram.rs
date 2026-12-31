//! What the pair's refusals are made of: for every case the corpus enumerates, the forms the translator refuses along the
//! path the interpreter actually takes, counted twice per form — as the FIRST refusal in a case, which is what a fix
//! unblocks now, and as a refusal anywhere in a case, which is what it unblocks once the earlier ones are gone
//! (docs/DECISIONS.md entry 652).
//!
//! usage: pair_histogram --dirs <prebuilt-dir>... | <blob> <base-hex> <symbols> | --self-check
//!
//! Why the interpreter's path and not a linear scan of the blob: a case is code with branches in it, and a form that sits
//! in a case's bytes but is never executed is not work. The path is taken by stepping the interpreter one instruction at a
//! time, which is the same engine the pair's left-hand side runs, so the two agree about what a case does.
//!
//! Why one instruction at a time through the builder: `build` with a limit of one instruction returns `PastEnd` when the
//! single instruction it decoded was accepted and it went looking for a second, so `PastEnd` here means "this instruction
//! translates" and only `Unsupported` and `StackPointer` are refusals. A refusal is therefore reported per instruction
//! rather than per block, which is what lets a case be counted for more than its first refusal.
use anyandroid_arm64::block::{build, BuildError};
use anyandroid_arm64::Machine;
use std::collections::BTreeMap;
use std::process::ExitCode;

/// The stack pointer both engines start a case at, as `examples/pair.rs` gives it.
const STACK_POINTER: u64 = 0x1_0000_0000;
/// The stop word in x[30], as the pair and the interpreter runner use.
const STOP_WORD: u64 = 0xdead_beef_dead_beef;

fn read_table(path: &str) -> Result<Vec<(String, u64)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut symbols = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (name, addr) = match fields.len() {
            0..=1 => continue,
            2 => (fields[0], fields[1]),
            _ => (fields[2], fields[0]),
        };
        match u64::from_str_radix(addr.trim_start_matches("0x"), 16) {
            Ok(a) => symbols.push((name.to_string(), a)),
            Err(e) => return Err(format!("{name}: address {addr} is not hex: {e}")),
        }
    }
    Ok(symbols)
}

/// Whether one instruction translates, and the word and reason when it does not.
fn refusal_at(mem: &[u8], pc: u64) -> Option<(u32, &'static str)> {
    match build(mem, pc, 1) {
        Ok(_) => None,
        // One instruction was accepted and the builder went looking for a second, which is not a refusal.
        Err(BuildError::PastEnd { .. }) => None,
        Err(BuildError::Unsupported { word, .. }) => Some((word, "unsupported")),
        Err(BuildError::HostFeature { feature }) => panic!("this host lacks {feature}"),
        Err(BuildError::StackPointer {
            word, form, field, ..
        }) => {
            // The form and the field are carried by the error, so a refusal names which of the two it was.
            let _ = (form, field);
            Some((word, "stack pointer"))
        }
    }
}

/// What one fixture contributed, so a row can print the corpus it listed rather than only the total.
struct Tally {
    cases: usize,
    refused: usize,
    clean: usize,
    faulted: usize,
    unstopped: usize,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: pair_histogram --dirs <prebuilt-dir>... | <blob> <base-hex> <symbols> | --self-check");
        return ExitCode::from(2);
    }
    if args[1] == "--self-check" {
        // The one thing that could silently break the counts: `build` with a limit of one instruction returns `PastEnd`
        // for an instruction it ACCEPTED, so a tool that read `PastEnd` as a refusal would report every instruction in
        // every case as refused. A `nop` must come back clean and an `adr` must come back refused, or the counts below
        // are measuring the tool.
        let mut mem = vec![0u8; 16];
        mem[0..4].copy_from_slice(&0xd2800000u32.to_le_bytes()); // movz x0, #0: a form 651 measured and covered
        mem[4..8].copy_from_slice(&0x00000000u32.to_le_bytes()); // UDF: unallocated, and no cut will ever cover it
        if refusal_at(&mem, 0).is_some() {
            eprintln!("pair_histogram: FAILED: a movz at 0x0 was reported as a refusal, so PastEnd is being read as a refusal");
            return ExitCode::from(1);
        }
        match refusal_at(&mem, 4) {
            Some((word, _)) => println!(
                "pair_histogram self-check: the movz is clean and 0x{word:08x} (UDF) is a refusal"
            ),
            None => {
                eprintln!("pair_histogram: FAILED: a UDF at 0x4 was not reported as a refusal");
                return ExitCode::from(1);
            }
        }
        return ExitCode::SUCCESS;
    }
    if args[1] == "--refuses" {
        // Ask the builder about one word, so a self-check's witness can be chosen by the builder's own answer rather than
        // by what the architecture says should be unallocated.
        let Some(word) = args
            .get(2)
            .and_then(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).ok())
        else {
            eprintln!("pair_histogram: --refuses needs a hex word");
            return ExitCode::from(2);
        };
        let mut mem = vec![0u8; 8];
        mem[0..4].copy_from_slice(&word.to_le_bytes());
        match refusal_at(&mem, 0) {
            Some((w, why)) => println!("pair_histogram: 0x{w:08x} is refused ({why})"),
            None => println!("pair_histogram: 0x{word:08x} is accepted"),
        }
        return ExitCode::SUCCESS;
    }
    if args[1] == "--words" {
        // Every instruction of a flat .text image, asked about one word at a time: the real object's frequency ranking
        // rather than the corpus's (docs/DECISIONS.md entry 656). Nothing is executed here, so this counts what a body of
        // code is made of, not what a case does.
        let Some(path) = args.get(2) else {
            eprintln!("pair_histogram: --words needs a flat .text file");
            return ExitCode::from(2);
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("pair_histogram: cannot read {path}: {e}");
                return ExitCode::from(1);
            }
        };
        let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
        let mut total = 0usize;
        let mut refused = 0usize;
        let mut at = 0usize;
        while at + 4 <= bytes.len() {
            let word = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
            total += 1;
            if refusal_at(&bytes, at as u64).is_some() {
                refused += 1;
                *counts.entry(word).or_insert(0) += 1;
            }
            at += 4;
        }
        let mut rows: Vec<(u32, usize)> = counts.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (word, count) in &rows {
            println!("objectform 0x{word:08x} {count}");
        }
        println!(
            "pair_histogram: {total} word(s) in {path}, {refused} refused ({} distinct encoding(s))",
            rows.len()
        );
        return ExitCode::SUCCESS;
    }
    if args[1] == "--dirs" {
        if args.len() < 3 {
            eprintln!("pair_histogram: --dirs needs at least one prebuilt directory");
            return ExitCode::from(2);
        }
        return dirs(&args[2..]);
    }
    if args.len() < 4 {
        eprintln!("usage: pair_histogram --dirs <prebuilt-dir>... | <blob> <base-hex> <symbols> | --self-check");
        return ExitCode::from(2);
    }
    let blob = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("pair_histogram: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let base = match u64::from_str_radix(args[2].trim_start_matches("0x"), 16) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("pair_histogram: base {} is not hex: {e}", args[2]);
            return ExitCode::from(2);
        }
    };
    let symbols = match read_table(&args[3]) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("pair_histogram: {e}");
            return ExitCode::from(1);
        }
    };
    let mut first: BTreeMap<u32, usize> = BTreeMap::new();
    let mut anywhere: BTreeMap<u32, usize> = BTreeMap::new();
    let t = one(&blob, base, &symbols, &args[3], &mut first, &mut anywhere);
    println!(
        "pair_histogram: {} case(s) enumerated from {} (the symbols table's case_* names), {} with a first refusal, {} with none, {} that faulted before their stop and {} that did not reach it",
        t.cases, args[3], t.refused, t.clean, t.faulted, t.unstopped
    );
    table(&first, &anywhere);
    ExitCode::SUCCESS
}

/// Every fixture directory the row listed, one after another, with one table over all of them: the corpus the pair
/// counts is the whole set, so the histogram that ranks the work is the whole set too.
fn dirs(list: &[String]) -> ExitCode {
    let mut first: BTreeMap<u32, usize> = BTreeMap::new();
    let mut anywhere: BTreeMap<u32, usize> = BTreeMap::new();
    let mut all = Tally {
        cases: 0,
        refused: 0,
        clean: 0,
        faulted: 0,
        unstopped: 0,
    };
    for dir in list {
        let blob_path = format!("{dir}/cases.text");
        let syms_path = format!("{dir}/cases.syms");
        let blob = match std::fs::read(&blob_path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("pair_histogram: cannot read {blob_path}: {e}");
                return ExitCode::from(1);
            }
        };
        let symbols = match read_table(&syms_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("pair_histogram: {e}");
                return ExitCode::from(1);
            }
        };
        let t = one(&blob, 0x0, &symbols, &syms_path, &mut first, &mut anywhere);
        println!(
            "pair_histogram: {dir}: {} case(s), {} with a first refusal, {} with none",
            t.cases, t.refused, t.clean
        );
        all.cases += t.cases;
        all.refused += t.refused;
        all.clean += t.clean;
        all.faulted += t.faulted;
        all.unstopped += t.unstopped;
    }
    println!(
        "pair_histogram: {} fixture director(ies), {} case(s) in all, {} with a first refusal, {} with none, {} that faulted before their stop and {} that did not reach it",
        list.len(), all.cases, all.refused, all.clean, all.faulted, all.unstopped
    );
    table(&first, &anywhere);
    ExitCode::SUCCESS
}

/// The ranked table: by first-refusal count, because that is what a fix unblocks now; the anywhere count breaks ties
/// and says what the form will unblock later.
fn table(first: &BTreeMap<u32, usize>, anywhere: &BTreeMap<u32, usize>) {
    let mut rows: Vec<(u32, usize, usize)> = first
        .iter()
        .map(|(w, f)| (*w, *f, anywhere.get(w).copied().unwrap_or(0)))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    for (word, f, a) in &rows {
        println!("form 0x{word:08x}: first {f}, anywhere {a}");
    }
    println!(
        "pair_histogram: {} distinct encoding(s) refused, {} first-refusal count(s) in all, {} anywhere count(s) in all",
        rows.len(),
        rows.iter().map(|r| r.1).sum::<usize>(),
        rows.iter().map(|r| r.2).sum::<usize>()
    );
}

/// One fixture's cases, stepping the interpreter and asking the builder about each instruction on the path.
fn one(
    blob: &[u8],
    base: u64,
    symbols: &[(String, u64)],
    label: &str,
    first: &mut BTreeMap<u32, usize>,
    anywhere: &mut BTreeMap<u32, usize>,
) -> Tally {
    let mut t = Tally {
        cases: 0,
        refused: 0,
        clean: 0,
        faulted: 0,
        unstopped: 0,
    };
    let Some((_, inputs_at)) = symbols.iter().find(|(n, _)| n == "in") else {
        eprintln!("pair_histogram: {label} has no `in` symbol, so its inputs are unknown");
        return t;
    };
    let at = (*inputs_at - base) as usize;
    if at + 64 > blob.len() {
        eprintln!("pair_histogram: the input table at 0x{inputs_at:x} is outside {label}");
        return t;
    }
    let mut inputs = [0u64; 8];
    for (i, slot) in inputs.iter_mut().enumerate() {
        let mut w = [0u8; 8];
        w.copy_from_slice(&blob[at + i * 8..at + i * 8 + 8]);
        *slot = u64::from_le_bytes(w);
    }

    for (name, addr) in symbols.iter().filter(|(n, _)| n.starts_with("case_")) {
        t.cases += 1;
        let mut m = Machine::new(blob.to_vec());
        m.pc = *addr;
        m.x[..8].copy_from_slice(&inputs);
        m.x[30] = STOP_WORD;
        m.sp = STACK_POINTER;
        m.nzcv = 0;

        let mut seen: Vec<u32> = Vec::new();
        let mut first_here: Option<(u32, u64)> = None;
        let mut steps = 0usize;
        let mut stopped = false;
        while steps < 10_000 {
            let pc = m.pc;
            if pc == STOP_WORD {
                stopped = true;
                break;
            }
            let refused = {
                let mem = m.mem.borrow();
                refusal_at(&mem, pc)
            };
            if let Some((word, why)) = refused {
                if first_here.is_none() {
                    first_here = Some((word, pc));
                }
                if !seen.contains(&word) {
                    seen.push(word);
                }
                if std::env::var("PAIR_HISTOGRAM_DEBUG").is_ok() {
                    eprintln!("pair_histogram: {name}: refused 0x{word:08x} at 0x{pc:x} ({why})");
                }
            }
            if m.step().is_err() {
                break;
            }
            steps += 1;
        }

        match first_here {
            Some((word, pc)) => {
                t.refused += 1;
                *first.entry(word).or_insert(0) += 1;
                println!("case {name}: first refusal 0x{word:08x} at 0x{pc:x}, {} distinct encoding(s) refused on the path", seen.len());
            }
            None => {
                t.clean += 1;
                println!("case {name}: no refusal on the path");
            }
        }
        for word in &seen {
            *anywhere.entry(*word).or_insert(0) += 1;
        }
        if std::env::var("PAIR_HISTOGRAM_CASE_FORMS").is_ok() {
            let words: Vec<String> = seen.iter().map(|w| format!("0x{w:08x}")).collect();
            println!("caseforms {name} {}", words.join(" "));
        }
        if !stopped {
            if first_here.is_none() {
                t.unstopped += 1;
            } else {
                t.faulted += 1;
            }
        }
    }
    t
}
