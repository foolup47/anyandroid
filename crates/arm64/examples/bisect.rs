//! Build the same block at growing instruction counts and print the vector slots after each, so the instruction that
//! clears a slot names itself (docs/DECISIONS.md entry 900).
use anyandroid_arm64::block::{build, Ctx, Ended, STOP};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let blob = std::fs::read(&args[0]).unwrap();
    let at = u64::from_str_radix(args[1].trim_start_matches("0x"), 16).unwrap();
    let upto: usize = args[2].parse().unwrap();
    for k in 1..=upto {
        let mut mem = blob.clone();
        let mut x = [0u64; 32];
        x[30] = 0xdead_beef_dead_beef;
        x[31] = 0x1_0000_0000;
        let mut ctx = Ctx {
            x,
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        match build(&mem, at, k) {
            Ok(b) => {
                let insns = b.insns;
                let end = b.end_pc;
                match b.run(&mut ctx) {
                    Ended::Next(n) => {
                        println!("k={k:2} insns={insns:2} end={end:#x} next={n:#x} v0={:08x} v1={:08x} v2={:08x}",
                            ctx.v[0] as u32, ctx.v[1] as u32, ctx.v[2] as u32);
                    }
                    Ended::Fault => println!("k={k} fault"),
                }
            }
            Err(e) => println!("k={k} refused: {e:?}"),
        }
        if k > 0 && false {
            break;
        }
        let _ = STOP;
    }
}
