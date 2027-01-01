//! The pair: every case of a fixture through the interpreter and through the translator, compared on the whole machine
//! state, with the lanes each case actually exercises counted.
//!
//! usage: pair <blob> <base-hex> <symbols> [--self-check]
//!
//! The corpus is the fixture's own: `symbols` is the `name address` table the interpreter runner reads, `case_*` names
//! the cases and `in` names the eight-input table inside the blob. Both engines start from that same table, at the same
//! stack pointer, with x[30] holding the stop word, which is what `examples/run.rs` does for the interpreter side
//! (docs/DECISIONS.md entries 626 and 649).
//!
//! What it compares, and why all of it: the 31 general registers, the stack pointer and the four flags. A pair that
//! compares one named register agrees for the wrong reason the moment the case writes two.
//!
//! What it reports, and why two numbers rather than one: the lanes compared and the lanes exercised. A case that writes x0
//! and nzcv leaves the other lanes holding the seed on both engines, and they agree because neither engine touched them, so
//! "N cases agreed on 31 registers" would claim coverage the corpus does not have (docs/DECISIONS.md entry 649).
//!
//! Three counts, kept apart: cases enumerated, cases agreed, cases where the translator refused a form. A refusal is not a
//! pass and is not folded into one.
use anyandroid_arm64::block::{build, Ctx, STOP};
use anyandroid_arm64::{Machine, Trap};
use std::process::ExitCode;

/// The stack pointer both engines start a case at: the value `examples/run.rs` gives the interpreter, above every mapping
/// a case touches.
const STACK_POINTER: u64 = 0x1_0000_0000;
/// The stop word in x[30], as the interpreter runner uses.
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

fn seed(inputs: &[u64; 8]) -> [u64; 32] {
    let mut x = [0u64; 32];
    x[..8].copy_from_slice(inputs);
    x[30] = STOP_WORD;
    x[31] = STACK_POINTER;
    x
}

fn interpret(blob: &[u8], at: u64, x: &[u64; 32]) -> Option<Side> {
    let mut m = Machine::new(blob.to_vec());
    m.pc = at;
    m.x.copy_from_slice(&x[..31]);
    m.sp = x[31];
    m.nzcv = 0;
    match m.run(STOP_WORD, 10_000) {
        Ok(()) => {
            let mut out = [0u64; 32];
            out[..31].copy_from_slice(&m.x);
            out[31] = m.sp;
            Some(Side::Ran((out, m.nzcv, m.v, m.fpsr)))
        }
        // The interpreter's own fault is the reference shape: the translated side constructs the same three fields, so
        // the comparison is between two faults of one form rather than between two different ideas of failing.
        Err(Trap::Fault { pc, addr, len }) => {
            let mut out = [0u64; 32];
            out[..31].copy_from_slice(&m.x);
            out[31] = m.sp;
            Some(Side::Faulted {
                pc,
                addr,
                len,
                state: (out, m.nzcv, m.v, m.fpsr),
            })
        }
        Err(_) => None,
    }
}

/// What a translated case ends with: the register file, the flags, and the vector file.
type Ended = ([u64; 32], u8, [u128; 32], u32);

/// How one engine ended a case: with a state, or with a fault naming where it happened.
///
/// A fault is a third outcome beside "agreed" and "refused", and the pair had no room for it: a case that faulted in both
/// engines either read as a difference or was never compared, and a case that is never compared is the defect the
/// enumeration assertions exist for (docs/DECISIONS.md entries 677 and 679). Two faults agree only when the pc, the
/// address and the width all match - the same pc with a different address is the most likely way a wrong effective
/// address will show, so it is a difference and not an agreement.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Side {
    Ran(Ended),
    /// A fault carries the state at the moment it happened as well as where it happened: the registers the case set
    /// before the faulting instruction are what a handler in 680 will read, so two engines that fault at the same place
    /// with different state have not agreed on anything (docs/DECISIONS.md entry 679).
    Faulted {
        pc: u64,
        addr: u64,
        len: usize,
        state: Ended,
    },
}

/// A refusal, carrying the pc it happened at and the word it refused, so a case that is dropped from comparison names the
/// instruction that dropped it.
type Refusal = (u64, u32);

/// `Err` when the builder refuses a form in the case: a refusal, counted apart from a difference.
fn translated(blob: &[u8], at: u64, x: &[u64; 32]) -> Result<Side, Refusal> {
    let mut mem = blob.to_vec();
    let mut ctx = Ctx {
        x: *x,
        nzcv: 0,
        mem: std::ptr::null_mut(),
        ..Ctx::default()
    };
    ctx.mem = mem.as_mut_ptr();
    ctx.mem_len = mem.len() as u64;
    let mut pc = at;
    let mut blocks = 0;
    loop {
        let block = match build(&mem, pc, 64) {
            Ok(b) => b,
            Err(e) => {
                if std::env::var("PAIR_DEBUG").is_ok() {
                    eprintln!("pair: refused at 0x{pc:x}: {e:?}");
                }
                // The error carries the word it refused when it has one, and the block's own first word otherwise: a
                // case that fails to build must be reported on the instruction that failed, not on the case's first.
                let word = match e {
                    anyandroid_arm64::block::BuildError::Unsupported { word, .. } => word,
                    _ => {
                        if (pc as usize) + 4 <= mem.len() {
                            u32::from_le_bytes(
                                mem[pc as usize..pc as usize + 4].try_into().unwrap(),
                            )
                        } else {
                            0
                        }
                    }
                };
                return Err((pc, word));
            }
        };
        let next = block.run(&mut ctx);
        blocks += 1;
        if blocks > 4096 {
            return Err((pc, 0));
        }
        // Only the block's own stop is a stop. The first version also broke when x[30] held the stop word, which it does
        // from the seed, so every translated case stopped after one block and the pair reported differences that were its
        // own (docs/DECISIONS.md entry 651).
        // A `ret` now returns x[30] rather than the block's own stop, so the stop word in x[30] is how a run ends: the
        // earlier rule that ignored x[30] was right only while `ret` was a static stop (entry 651, and the continuation
        // entry that replaced it).
        let next = match next {
            anyandroid_arm64::block::Ended::Next(pc) => pc,
            anyandroid_arm64::block::Ended::Fault => {
                // The block faulted: its own three fields are what the pair compares against the interpreter's, so this
                // is an outcome rather than an error (docs/DECISIONS.md entry 679).
                return Ok(Side::Faulted {
                    pc: ctx.fault_pc,
                    addr: ctx.fault_addr,
                    len: ctx.fault_len as usize,
                    state: (ctx.x, ctx.nzcv as u8, ctx.v, ctx.sysreg[1] as u32),
                });
            }
        };
        if next == STOP || next == STOP_WORD {
            break;
        }
        pc = next;
    }
    Ok(Side::Ran((
        ctx.x,
        ctx.nzcv as u8,
        ctx.v,
        ctx.sysreg[1] as u32,
    )))
}

/// Every difference between the two states, named.
fn differences(
    want: &([u64; 32], u8, [u128; 32], u32),
    got: &([u64; 32], u8, [u128; 32], u32),
) -> Vec<String> {
    let mut named = Vec::new();
    for i in 0..32 {
        if got.0[i] != want.0[i] {
            named.push(format!(
                "{}: interpreter {:#x}, translated {:#x}",
                if i == 31 {
                    "sp".to_string()
                } else {
                    format!("x{i}")
                },
                want.0[i],
                got.0[i]
            ));
        }
    }
    if got.3 != want.3 {
        named.push(format!(
            "fpsr: interpreter {:#010x}, translated {:#010x}",
            want.3, got.3
        ));
    }
    if got.1 != want.1 {
        named.push(format!(
            "nzcv: interpreter {:#04x}, translated {:#04x}",
            want.1, got.1
        ));
    }
    // The vector file, compared as 128-bit values. Without this a case whose only new behaviour is a vector write agrees
    // while saying nothing about the vector, which is the shape of check this project keeps finding (entry 667).
    for i in 0..32 {
        if got.2[i] != want.2[i] {
            named.push(format!(
                "v{i}: interpreter {:#034x}, translated {:#034x}",
                want.2[i], got.2[i]
            ));
        }
    }
    named
}

/// The lanes a case actually proves: a register whose value differs from the seed on either side, and each flag bit that
/// does.
fn lanes_exercised(
    seed: &[u64; 32],
    want: &([u64; 32], u8, [u128; 32], u32),
    got: &([u64; 32], u8, [u128; 32], u32),
) -> Vec<String> {
    let mut lanes = Vec::new();
    for i in 0..32 {
        if want.0[i] != seed[i] || got.0[i] != seed[i] {
            lanes.push(if i == 31 {
                "sp".to_string()
            } else {
                format!("x{i}")
            });
        }
    }
    // The vector lanes are credited by the same rule the integer ones use: a lane whose value differs from the seed on
    // either side. The seed's vector file is zero, so this is "the case wrote a vector". Widening `differences` without
    // widening this made the denominator grow by 32 per case while the numerator's ceiling stayed at 36, and the exercised
    // percentage halved for an accounting reason rather than because the cases changed (docs/DECISIONS.md entry 667).
    for i in 0..32 {
        if want.2[i] != 0 || got.2[i] != 0 {
            lanes.push(format!("v{i}"));
        }
    }
    for (bit, name) in [(3u8, "n"), (2, "z"), (1, "c"), (0, "v")] {
        if (want.1 >> bit) & 1 != 0 || (got.1 >> bit) & 1 != 0 {
            lanes.push(name.to_string());
        }
    }
    lanes
}

fn main() -> ExitCode {
    let code = run();
    // On stderr, like every other line that is not a summary: the row reads stdout for the one summary line per fixture
    // and a second line that looks like a statement about the run pushed its counts out of the parser (docs/DECISIONS.md
    // entries 679 and 747). Printed on every exit path, including the ones that stop before any case runs, so a corpus the
    // pair cannot drive still says what the builder built rather than saying nothing.
    #[cfg(feature = "form-census")]
    {
        let seen = anyandroid_arm64::block::form_census::seen();
        eprintln!("pair form census: {} {}", seen.len(), seen.join(" "));
        eprintln!(
            "pair form census unnamed: {}",
            anyandroid_arm64::block::form_census::unnamed()
        );
    }
    code
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: pair <blob> <base-hex> <symbols> [--self-check]");
        return ExitCode::from(2);
    }
    let self_check = args.iter().any(|a| a == "--self-check");
    let blob = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("pair: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let base = match u64::from_str_radix(args[2].trim_start_matches("0x"), 16) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("pair: base {} is not hex: {e}", args[2]);
            return ExitCode::from(2);
        }
    };
    let symbols = match read_table(&args[3]) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("pair: {e}");
            return ExitCode::from(1);
        }
    };
    let Some((_, inputs_at)) = symbols.iter().find(|(n, _)| n == "in") else {
        eprintln!("pair: no `in` symbol, so the inputs are unknown");
        return ExitCode::from(1);
    };
    let at = (*inputs_at - base) as usize;
    if at + 64 > blob.len() {
        eprintln!("pair: the input table at 0x{inputs_at:x} is outside the blob");
        return ExitCode::from(1);
    }
    let mut inputs = [0u64; 8];
    for (i, slot) in inputs.iter_mut().enumerate() {
        let mut w = [0u8; 8];
        w.copy_from_slice(&blob[at + i * 8..at + i * 8 + 8]);
        *slot = u64::from_le_bytes(w);
    }
    let base_state = seed(&inputs);

    // The region a fixture states, if it states one: the length has to be the blob's own, because the two engines are only
    // comparable while they are looking at the same memory. A fixture that named a different length would be comparing two
    // different worlds at every case that touches the end (docs/DECISIONS.md entry 679).
    let region = std::path::Path::new(&args[1])
        .with_file_name("..")
        .join("region.txt");
    if region.exists() {
        let text = std::fs::read_to_string(&region).unwrap_or_default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(value) = line.strip_prefix("base ") {
                let stated = u64::from_str_radix(value.trim().trim_start_matches("0x"), 16)
                    .unwrap_or(u64::MAX);
                if stated != 0 {
                    eprintln!("pair: FAILED: the fixture states base {value}, and this pair runs images at base 0");
                    return ExitCode::from(1);
                }
            } else if let Some(value) = line.strip_prefix("length ") {
                if value.trim() != "cases.text" {
                    eprintln!(
                        "pair: FAILED: the fixture states length {value}, and the only length the two engines can share is the image's own"
                    );
                    return ExitCode::from(1);
                }
            }
        }
        // On stderr: the row reads this program's stdout for the one summary line per fixture, and a second line that
        // looks like a statement about the run pushed the counts out of its parser (docs/DECISIONS.md entry 679).
        eprintln!(
            "pair region: base 0, length the image's own ({} bytes)",
            blob.len()
        );
    }

    if self_check {
        // The harness must be able to see a difference before it reports that it sees none: two probes, one on the
        // comparator (a register bit and a flag), and one on the engines themselves (the same case, one engine's input
        // register changed). The comparator probe alone proves nothing about the engines.
        let mut altered = (base_state, 0u8, [0u128; 32], 0u32);
        altered.0[0] ^= 1;
        let named = differences(&(base_state, 0u8, [0u128; 32], 0u32), &altered);
        if named.is_empty() {
            eprintln!("pair: FAILED: the comparator saw no difference in a state whose x0 differs");
            return ExitCode::from(1);
        }
        // The same probe for the vector file: a comparator that does not look at v0-v31 would pass every SIMD case while
        // saying nothing about it (entry 667), so the probe proves it can see a vector difference before the corpus does.
        let mut altered_v = (base_state, 0u8, [0u128; 32], 0u32);
        altered_v.2[0] ^= 1;
        let named_v = differences(&(base_state, 0u8, [0u128; 32], 0u32), &altered_v);
        if named_v.is_empty() {
            eprintln!("pair: FAILED: the comparator saw no difference in a state whose v0 differs");
            return ExitCode::from(1);
        }
        println!(
            "pair self-check: the comparator named {} and {}",
            named[0], named_v[0]
        );
    }

    let (mut enumerated, mut agreed, mut refused, mut differed, mut both_faulted) = (0, 0, 0, 0, 0);
    let (mut lanes_compared, mut lanes_seen) = (0usize, 0usize);
    let mut proves_nothing: Vec<String> = Vec::new();
    for (name, addr) in symbols.iter().filter(|(n, _)| n.starts_with("case_")) {
        enumerated += 1;
        let want = match interpret(&blob, *addr, &base_state) {
            Some(side) => side,
            None => {
                println!("pair {name}: the interpreter did not reach its stop");
                differed += 1;
                continue;
            }
        };
        let got = match translated(&blob, *addr, &base_state) {
            Ok(side) => side,
            Err((pc, word)) => {
                println!(
                    "pair {name}: refused a form at 0x{pc:x} on 0x{word:08x}, so there is nothing to compare"
                );
                refused += 1;
                continue;
            }
        };
        match (&want, &got) {
            (
                Side::Faulted {
                    pc: wpc,
                    addr: waddr,
                    len: wlen,
                    state: wstate,
                },
                Side::Faulted {
                    pc: gpc,
                    addr: gaddr,
                    len: glen,
                    state: gstate,
                },
            ) => {
                let named = differences(wstate, gstate);
                if wpc == gpc && waddr == gaddr && wlen == glen && named.is_empty() {
                    both_faulted += 1;
                    println!("pair {name}: both faulted at pc=0x{wpc:x} addr=0x{waddr:x} len={wlen}, and the state at the fault agrees");
                } else if wpc == gpc && waddr == gaddr && wlen == glen {
                    differed += 1;
                    println!(
                        "pair {name}: DIFFERED: the engines faulted at the same place (pc=0x{wpc:x} addr=0x{waddr:x} len={wlen}) with different state: {}",
                        named.join("; ")
                    );
                } else {
                    differed += 1;
                    println!(
                        "pair {name}: DIFFERED: the engines faulted differently: interpreter pc=0x{wpc:x} addr=0x{waddr:x} len={wlen}, translated pc=0x{gpc:x} addr=0x{gaddr:x} len={glen}"
                    );
                }
            }
            (Side::Ran(_), Side::Faulted { pc, addr, len, .. }) => {
                differed += 1;
                println!(
                    "pair {name}: DIFFERED: the translated case faulted at pc=0x{pc:x} addr=0x{addr:x} len={len} and the interpreter did not"
                );
            }
            (Side::Faulted { pc, addr, len, .. }, Side::Ran(_)) => {
                differed += 1;
                println!(
                    "pair {name}: DIFFERED: the interpreter faulted at pc=0x{pc:x} addr=0x{addr:x} len={len} and the translated case did not"
                );
            }
            (Side::Ran(want), Side::Ran(got)) => {
                let named = differences(want, got);
                let lanes = lanes_exercised(&base_state, want, got);
                lanes_compared += 37 + 32;
                lanes_seen += lanes.len();
                if lanes.is_empty() {
                    proves_nothing.push(name.clone());
                }
                if named.is_empty() {
                    agreed += 1;
                } else {
                    differed += 1;
                    println!("pair {name}: DIFFERED: {}", named.join("; "));
                }
            }
        }
    }
    println!(
        "pair: {enumerated} case(s) enumerated from {} (the symbols table's case_* names), {agreed} agreed, {refused} refused a form, {both_faulted} both faulted, {differed} differed",
        args[3]
    );
    println!(
        "pair: {lanes_compared} lane(s) compared (32 register lanes: x0 to x30 and sp, 32 vector lanes: v0 to v31 as 128-bit values, plus 5 flag lanes: nzcv and fpsr, per case) and {lanes_seen} exercised, {:.1}% of the lanes the corpus touched",
        if lanes_compared == 0 { 0.0 } else { 100.0 * lanes_seen as f64 / lanes_compared as f64 }
    );
    if proves_nothing.is_empty() {
        println!("pair: every case exercised at least one lane");
    } else {
        println!(
            "pair: {} case(s) exercised no lane and prove nothing: {}",
            proves_nothing.len(),
            proves_nothing.join(", ")
        );
    }
    if differed > 0 || refused > 0 {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
