//! Does a guest rounding mode stay in the guest? Run a case that sets FPCR to round-toward-zero, then read the host's
//! MXCSR back: the prologue syncs it from FPCR and the epilogue restores the host's value, and this reads rather than
//! assumes (docs/DECISIONS.md entry 900).
use anyandroid_arm64::block::{build, Ctx, Ended, STOP};

/// The host's MXCSR, read rather than assumed. `_mm_getcsr` is deprecated in favour of inline assembly, and the value is
/// the whole point of this instrument: the prologue syncs it from FPCR and the epilogue puts the host's back
/// (docs/DECISIONS.md entry 900).
fn mxcsr() -> u32 {
    let mut value: u32 = 0;
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut value, options(nostack, preserves_flags));
    }
    value
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let blob = std::fs::read(&args[0]).unwrap();
    let at = u64::from_str_radix(args[1].trim_start_matches("0x"), 16).unwrap();
    let mut x = [0u64; 32];
    for (i, a) in args[2..10].iter().enumerate() {
        x[i] = u64::from_str_radix(a.trim_start_matches("0x"), 16).unwrap();
    }
    x[30] = 0xdead_beef_dead_beef;
    x[31] = 0x1_0000_0000;
    let before = mxcsr();
    let mut mem = blob.clone();
    let mut ctx = Ctx {
        x,
        nzcv: 0,
        mem: std::ptr::null_mut(),
        ..Ctx::default()
    };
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
    let after = mxcsr();
    println!("mxcsr before {before:#06x}, after {after:#06x}");
    println!(
        "guest result x0 {:#010x}, fpcr read back {:#x}",
        ctx.x[0] as u32, ctx.sysreg[0]
    );
    println!("guest mxcsr {:#06x}", ctx.mxcsr_guest);
    if before == after {
        println!("the host's mxcsr is the value it was: the guest mode did not leak");
    } else {
        println!("FAILED: the host's mxcsr changed from {before:#06x} to {after:#06x}");
    }
}
