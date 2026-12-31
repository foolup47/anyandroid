//! Does the host record anything when DAZ turns a denormal input into zero? Read MXCSR around one `mulss` rather than
//! assume the denormal-operand flag is set: DAZ acts at the point of read, and if the operand never reaches the
//! multiplier as a denormal there may be nothing to record (docs/DECISIONS.md entry 911).
fn mxcsr() -> u32 {
    let mut value: u32 = 0;
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut value, options(nostack, preserves_flags));
    }
    value
}

fn set_mxcsr(value: u32) {
    unsafe {
        std::arch::asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, preserves_flags));
    }
}

fn names(v: u32) -> String {
    let bits = [
        (0x01, "IE"),
        (0x02, "DE"),
        (0x04, "ZE"),
        (0x08, "OE"),
        (0x10, "UE"),
        (0x20, "PE"),
    ];
    let on: Vec<&str> = bits
        .iter()
        .filter(|(b, _)| v & b != 0)
        .map(|(_, n)| *n)
        .collect();
    if on.is_empty() {
        "none".to_string()
    } else {
        on.join("|")
    }
}

fn main() {
    let host = mxcsr();
    // All six exceptions masked, round to nearest, and the control bits set from the argument: --daz sets FTZ and DAZ.
    let want_daz = std::env::args().any(|a| a == "--daz");
    let mut base = (host & !0x3fu32) | 0x1f80;
    if want_daz {
        base |= 0x8000 | 0x40;
    }
    set_mxcsr(base);
    let before = mxcsr();
    let a: f32 = f32::from_bits(0x0000_0001); // the smallest single-precision denormal
    let b: f32 = 1.0;
    let mut out: f32 = 0.0;
    unsafe {
        std::arch::asm!(
            "movss xmm0, [{a}]",
            "mulss xmm0, [{b}]",
            "movss [{o}], xmm0",
            a = in(reg) &a,
            b = in(reg) &b,
            o = in(reg) &mut out,
            out("xmm0") _,
            options(nostack),
        );
    }
    let after = mxcsr();
    println!(
        "daz {}: mxcsr before {:#06x} flags {} | after {:#06x} flags {} | result {:#010x}",
        want_daz,
        before,
        names(before),
        after,
        names(after),
        out.to_bits()
    );
    set_mxcsr(host);
}
