//! What one block run costs, measured on a block that does nothing (docs/DECISIONS.md entry 697).
//!
//! usage: block_micro [iterations]
//!
//! The P0 bench says a block run costs about 500 nanoseconds for 2.86 guest instructions, which is fourteen times what the
//! interpreter charges for an instruction. A number that large has to be split before anything is changed: this example
//! builds one block of `nop` words and runs it in a loop, so the fixed cost of a run - the call, the copy into the
//! executable page, the prologue and the epilogue - is measured on its own, with no guest work in it at all.
use anyandroid_arm64::block::{build, Ctx};
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let iterations: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_000_000);
    let mem = vec![0u8; 0x1000];
    // 0xd503201f is `nop`: a word the builder accepts and the emitted code does almost nothing for.
    let mut code = vec![0u8; 0x100];
    for i in 0..4 {
        code[i * 4..i * 4 + 4].copy_from_slice(&0xd503_201fu32.to_le_bytes());
    }
    let mut image = mem.clone();
    image[0x100..0x110].copy_from_slice(&code[..0x10]);
    let mut ctx = Ctx {
        mem: image.as_mut_ptr(),
        mem_len: image.len() as u64,
        ..Ctx::default()
    };
    for insns in [1usize, 2, 4] {
        let block = match build(&image, 0x100, insns) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("block_micro: the builder refused {insns} nop(s): {e:?}");
                return ExitCode::from(1);
            }
        };
        let started = Instant::now();
        for _ in 0..iterations {
            std::hint::black_box(block.run(&mut ctx));
        }
        let nanos = started.elapsed().as_nanos();
        println!(
            "block_micro: {} nop(s), {} bytes of emitted code, {} run(s), {} ns per run, {} ns per instruction",
            block.insns,
            block.bytes.len(),
            iterations,
            nanos / iterations as u128,
            nanos / (iterations as u128 * block.insns as u128)
        );
    }
    // The same measurement for a block that touches memory, because the P0 instruction stream is mostly loads and stores
    // and the bounds-checked access function in front of each one is where a per-instruction cost would hide: ldr x0,[x1],
    // add x0,x0,#1, str x0,[x1], with x1 pointing inside the image.
    //
    // Thirty-two instructions rather than three, because three is below this measurement's resolution on a host with a
    // coarse clock: at 3 ns per instruction and a 90 ns fixed cost a three-instruction differential adds 9 to 15 ns to the
    // baseline, which is inside the scatter and produced a negative sample on EPYC 7763 Windows (docs/DECISIONS.md entry
    // 713). The pattern is the same three words repeated, so the quantity is still per-instruction cost and the count is
    // printed beside it.
    const MEM_INSNS: usize = 32;
    let pattern: [u32; 3] = [0xf940_0020, 0x9100_0400, 0xf900_0020];
    let mut words = Vec::with_capacity(MEM_INSNS);
    for i in 0..MEM_INSNS {
        words.push(pattern[i % 3]);
    }
    let mut image = mem.clone();
    let mut code = Vec::new();
    for w in &words {
        code.extend_from_slice(&w.to_le_bytes());
    }
    image[0x100..0x100 + code.len()].copy_from_slice(&code);
    let mut ctx = Ctx {
        mem: image.as_mut_ptr(),
        mem_len: image.len() as u64,
        ..Ctx::default()
    };
    ctx.x[1] = 0x200;
    let block = match build(&image, 0x100, MEM_INSNS) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("block_micro: the builder refused the load/store block: {e:?}");
            return ExitCode::from(1);
        }
    };
    let started = Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(block.run(&mut ctx));
    }
    let nanos = started.elapsed().as_nanos();
    println!(
        "block_micro: {} instruction(s) touching memory (ldr, add, str), {} bytes of emitted code, {} ns per run, {} ns per instruction",
        block.insns,
        block.bytes.len(),
        nanos / iterations as u128,
        nanos / (iterations as u128 * block.insns as u128)
    );
    ExitCode::SUCCESS
}
