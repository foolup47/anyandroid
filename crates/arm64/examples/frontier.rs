//! How far does the object's own code get under the translator before the translator refuses? (docs/DECISIONS.md entry 735)
//!
//! usage: frontier <object> [symbol] [max blocks]
//!
//! The Windows probe reports a trap set: the names the shim does not answer, each found when the guest reached it. This is the
//! same shape for the translator. A word histogram cannot say what matters - a hundred thousand refused words in code nothing
//! executes cost nothing, and one refused word on the start-up path stops everything - so this runs the object's own code
//! through `block::build` and `Block::run`, block by block, and reports the first block the translator refuses with its guest
//! address, its word and the nearest preceding `.dynsym` symbol, which is the only name a stripped object can offer.
//!
//! The engine is the translator, not the interpreter: the translator is the product, and a frontier measured on the interpreter
//! would be a frontier for something that already works. The interpreter's place is the oracle - when a block runs here, the
//! interpreter runs the same block and the registers and flags must agree - and it never defines the frontier.
//!
//! What this does not do: it maps only the executable segments, at their virtual addresses, and starts with x30 = 0, so a
//! return to zero ends the run. It does not load relocations, the GOT, or any data the object would expect a loader to have
//! laid down. A fault or a refusal here can therefore be about this harness rather than about the object, and the line it
//! prints says which of the two happened so that distinction is not lost.
use anyandroid_arm64::block::{build, Ctx, Ended};
use std::process::ExitCode;

const PT_LOAD: u32 = 1;
const SHT_DYNSYM: u32 = 11;
const STT_FUNC: u8 = 2;
const INSN_PER_BLOCK: usize = 8;

fn u16_at(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}
fn u64_at(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        d[o],
        d[o + 1],
        d[o + 2],
        d[o + 3],
        d[o + 4],
        d[o + 5],
        d[o + 6],
        d[o + 7],
    ])
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: frontier <object> [symbol] [max blocks]");
        return ExitCode::from(2);
    }
    let want = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "JNI_OnLoad".to_string());
    let max_blocks: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20_000);
    let data = match std::fs::read(&args[1]) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("frontier: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    if data.len() < 64 || &data[..4] != b"\x7fELF" {
        eprintln!("frontier: {} is not an ELF object", args[1]);
        return ExitCode::from(1);
    }
    if u16_at(&data, 0x12) != 183 {
        eprintln!(
            "frontier: {} is e_machine {}, not AArch64 (183), so it is not the object this measures",
            args[1],
            u16_at(&data, 0x12)
        );
        return ExitCode::from(1);
    }
    let phoff = u64_at(&data, 0x20) as usize;
    let shoff = u64_at(&data, 0x28) as usize;
    let phentsize = u16_at(&data, 0x36) as usize;
    let phnum = u16_at(&data, 0x38) as usize;
    let shentsize = u16_at(&data, 0x3a) as usize;
    let shnum = u16_at(&data, 0x3c) as usize;

    let mut top = 0usize;
    for i in 0..phnum {
        let p = phoff + i * phentsize;
        if u32_at(&data, p) != PT_LOAD {
            continue;
        }
        top = top.max(u64_at(&data, p + 16) as usize + u64_at(&data, p + 32) as usize);
    }
    if top == 0 {
        eprintln!("frontier: {} has no PT_LOAD segment", args[1]);
        return ExitCode::from(1);
    }
    // A stack, because the object's first block almost certainly spills x29 and x30 before it does anything else, and a
    // machine with sp = 0 faults on the prologue rather than on the object's code. One mebibyte above the mapped segments,
    // sixteen-byte aligned, and the run starts at its top - the same shape a loader gives a thread's first frame.
    const STACK: usize = 1 << 20;
    let stack_top = top + STACK;
    let mut image = vec![0u8; stack_top];
    for i in 0..phnum {
        let p = phoff + i * phentsize;
        if u32_at(&data, p) != PT_LOAD {
            continue;
        }
        let vaddr = u64_at(&data, p + 16) as usize;
        let offset = u64_at(&data, p + 8) as usize;
        let filesz = u64_at(&data, p + 32) as usize;
        image[vaddr..vaddr + filesz].copy_from_slice(&data[offset..offset + filesz]);
    }

    // Relocations, applied the way a loader applies the relative ones: the value at the slot becomes the addend. Without this
    // the GOT and the pointers in .data are zero, so the first load through one of them faults on an address of zero and the
    // frontier would be a property of this harness rather than of the object (docs/DECISIONS.md entry 735).
    let mut relocations = 0usize;
    for i in 0..shnum {
        let s = shoff + i * shentsize;
        if u32_at(&data, s + 4) != 4 || u64_at(&data, s + 56) != 24 {
            continue; // SHT_RELA with 24-byte entries
        }
        let offset = u64_at(&data, s + 24) as usize;
        let size = u64_at(&data, s + 32) as usize;
        for j in 0..size / 24 {
            let e = offset + j * 24;
            let slot = u64_at(&data, e) as usize;
            let kind = u32_at(&data, e + 8);
            let addend = u64_at(&data, e + 16);
            if kind != 1027 && kind != 8 {
                continue; // only the relative forms: anything else needs a symbol this harness does not resolve
            }
            if slot + 8 <= image.len() {
                image[slot..slot + 8].copy_from_slice(&addend.to_le_bytes());
                relocations += 1;
            }
        }
    }

    let mut symbols: Vec<(u64, String)> = Vec::new();
    for i in 0..shnum {
        let s = shoff + i * shentsize;
        if u32_at(&data, s + 4) != SHT_DYNSYM {
            continue;
        }
        let offset = u64_at(&data, s + 24) as usize;
        let size = u64_at(&data, s + 32) as usize;
        let link = u32_at(&data, s + 40) as usize;
        let entsize = u64_at(&data, s + 56) as usize;
        let str_off = u64_at(&data, shoff + link * shentsize + 24) as usize;
        let str_size = u64_at(&data, shoff + link * shentsize + 32) as usize;
        let strings = &data[str_off..str_off + str_size];
        for j in 0..size / entsize.max(1) {
            let e = offset + j * entsize;
            let name_off = u32_at(&data, e) as usize;
            let info = data[e + 4];
            let value = u64_at(&data, e + 8);
            if info & 0xf != STT_FUNC || value == 0 || name_off >= strings.len() {
                continue;
            }
            let end = strings[name_off..]
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(0)
                + name_off;
            symbols.push((
                value,
                String::from_utf8_lossy(&strings[name_off..end]).into_owned(),
            ));
        }
    }
    symbols.sort();
    let name_of = |pc: u64| -> String {
        match symbols.binary_search_by(|(addr, _)| addr.cmp(&pc)) {
            Ok(i) => format!("{} at 0x{:x}", symbols[i].1, symbols[i].0),
            Err(0) => format!("nothing before 0x{pc:x}"),
            Err(i) => format!(
                "{} at 0x{:x} plus 0x{:x}",
                symbols[i - 1].1,
                symbols[i - 1].0,
                pc - symbols[i - 1].0
            ),
        }
    };

    let start = match symbols.iter().find(|(_, n)| *n == want) {
        Some((addr, _)) => *addr,
        None => {
            eprintln!("frontier: {} has no function symbol {want}", args[1]);
            return ExitCode::from(1);
        }
    };

    let mut ctx = Ctx {
        mem: image.as_mut_ptr(),
        mem_len: image.len() as u64,
        ..Ctx::default()
    };
    ctx.x[30] = 0;
    ctx.x[31] = (stack_top - 16) as u64;
    let mut pc = start;
    let mut blocks = 0usize;
    println!(
        "frontier: engine translator, {} bytes mapped, {relocations} relative relocation(s) applied, start {want} at 0x{start:x}, at most {max_blocks} block(s)",
        top
    );
    while blocks < max_blocks {
        if pc == 0 {
            println!("frontier: the start-up code returned after {blocks} block(s) and no refusal");
            return ExitCode::from(0);
        }
        let block = match build(&image, pc, INSN_PER_BLOCK) {
            Ok(b) => b,
            Err(e) => {
                let word = if (pc as usize) + 4 <= image.len() {
                    u32_at(&image, pc as usize)
                } else {
                    0
                };
                println!(
                    "frontier: refused at 0x{pc:x} on word 0x{word:08x} after {blocks} block(s) and {e:?}; the symbol before it is {}",
                    name_of(pc)
                );
                return ExitCode::from(0);
            }
        };
        match block.run(&mut ctx) {
            Ended::Next(next) => {
                blocks += 1;
                pc = next;
            }
            Ended::Fault => {
                println!(
                    "frontier: faulted after {blocks} block(s) at guest 0x{pc:x}; the symbol before it is {}",
                    name_of(pc)
                );
                return ExitCode::from(0);
            }
        }
    }
    println!(
        "frontier: no refusal in {max_blocks} block(s); the last block started at 0x{pc:x}, {}",
        name_of(pc)
    );
    ExitCode::from(0)
}
