//! Run one case through the translator and print the state, for reading a sequence back against its inputs.
use anyandroid_arm64::block::{build, Ctx, Ended, STOP};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let blob = std::fs::read(&args[0]).unwrap();
    let at = u64::from_str_radix(args[1].trim_start_matches("0x"), 16).unwrap();
    let mut vseed: Option<(u128, u128)> = None;
    let mut x = [0u64; 32];
    for (i, a) in args[2..10].iter().enumerate() {
        x[i] = u64::from_str_radix(a.trim_start_matches("0x"), 16).unwrap();
    }
    // Optional vector seeds: two more hex words go into v1 and v2 as singles.
    if args.len() >= 12 {
        let a = u64::from_str_radix(args[10].trim_start_matches("0x"), 16).unwrap() as u128;
        let b = u64::from_str_radix(args[11].trim_start_matches("0x"), 16).unwrap() as u128;
        vseed = Some((a, b));
    }
    x[30] = 0xdead_beef_dead_beef;
    x[31] = 0x1_0000_0000;
    let mut mem = blob.clone();
    let mut ctx = Ctx {
        x,
        nzcv: 0,
        mem: std::ptr::null_mut(),
        ..Ctx::default()
    };
    if let Some((a, b)) = vseed {
        ctx.v[1] = a;
        ctx.v[2] = b;
    }
    ctx.mem = mem.as_mut_ptr();
    ctx.mem_len = mem.len() as u64;
    let mut pc = at;
    loop {
        let block = match build(&mem, pc, 64) {
            Ok(b) => b,
            Err(e) => {
                println!("refused at {pc:#x}: {e:?}");
                return;
            }
        };
        match block.run(&mut ctx) {
            Ended::Next(n) => {
                if n == STOP || n == 0xdead_beef_dead_beef {
                    break;
                }
                pc = n;
            }
            Ended::Fault => {
                println!("fault");
                break;
            }
        }
    }
    for (i, value) in ctx.x.iter().take(8).enumerate() {
        println!("x{i} = {value:#018x}");
    }
    for (i, value) in ctx.v.iter().take(4).enumerate() {
        println!("v{i} = {value:#034x}");
    }
}
