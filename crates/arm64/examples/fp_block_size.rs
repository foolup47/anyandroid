//! What one floating-point block costs: its length in bytes, and the time to run it once over a fixed number of
//! iterations. This is how the input-denormal test's cost is a number this host printed rather than a claim in a comment
//! (docs/DECISIONS.md entry 913).
use anyandroid_arm64::block::{build, Ctx};
use std::time::Instant;

fn main() {
    let word = u32::from_str_radix(
        std::env::args().nth(1).unwrap().trim_start_matches("0x"),
        16,
    )
    .unwrap();
    let iterations: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2_000_000);
    let mut mem = vec![0u8; 0x3000];
    mem[0x1000..0x1004].copy_from_slice(&word.to_le_bytes());
    mem[0x1004..0x1008].copy_from_slice(&0xd65f_03c0u32.to_le_bytes());
    let block = match build(&mem, 0x1000, 2) {
        Ok(b) => b,
        Err(e) => {
            println!("0x{word:08x}: refused {e:?}");
            return;
        }
    };
    let mut ctx = Ctx {
        x: [0; 32],
        nzcv: 0,
        mem: std::ptr::null_mut(),
        ..Ctx::default()
    };
    ctx.mem = mem.as_mut_ptr();
    ctx.mem_len = mem.len() as u64;
    for _ in 0..10_000 {
        let _ = block.run(&mut ctx);
    }
    let start = Instant::now();
    for _ in 0..iterations {
        let _ = block.run(&mut ctx);
    }
    let ns = start.elapsed().as_nanos() as f64 / iterations as f64;
    println!(
        "0x{word:08x}: block {} bytes, {ns:.1} ns per run over {iterations} iterations",
        block.bytes.len()
    );
}
