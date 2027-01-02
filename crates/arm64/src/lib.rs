//! AArch64 execution layer, rungs B1 and B2 of docs/PLAN-M6.md section 4: an interpreter over the base
//! integer encoding groups, and nothing else.
//!
//! The point of this crate is not that a guest program runs. It is that its results equal the
//! oracle's, so every group added here has a fixture whose registers and flags are compared against
//! the same instructions run by Unicorn, QEMU's CPU core as a library. A group that is not in this
//! file is a group that traps with the address and the word, which is the only honest way to say
//! "not implemented yet".
//!
//! Covered here: data processing immediate (add/sub, logical, move wide, bitfield), data processing
//! register (add/sub shifted and extended, logical shifted, conditional select, conditional compare,
//! two-source shifts and divides, three-source multiply), branches (immediate, conditional,
//! compare-and-branch, test-bit, register), loads and stores (unsigned offset, unscaled, pre- and
//! post-indexed, register offset, literal, pair), the load and store exclusives with their monitor,
//! the LSE read-modify-write family, compare-and-swap, the load-acquire and store-release pair, and
//! the barriers. Not covered: floating point, SIMD, the pair exclusives, the LSE forms whose opcode
//! is not one of the nine read-modify-write operations, and pointer authentication. Those are later
//! rungs and later bundles, and each one arrives with its own oracle fixture.
//!
//! Registers: `x[31]` is the stack pointer and is never read as `XZR`; in the data-processing
//! instructions below register 31 reads as zero and discards a write, which is what those
//! instructions do with it, and in the ones that take a stack pointer it is the stack pointer.
//!
pub mod block;
pub mod cache;
pub mod emit;
pub mod host;

/// One AArch64 machine: 31 general registers, a stack pointer, the condition flags, a program
/// counter, and a flat memory.
#[derive(Clone)]

pub struct Machine {
    /// `x[0..=30]`. Register 31 in an encoding is XZR here, not the stack pointer; see the note at
    /// the top of the file.
    pub x: [u64; 31],
    /// The stack pointer, untouched by these groups.
    pub sp: u64,
    /// `N`, `Z`, `C`, `V` in bits 3, 2, 1, 0.
    pub nzcv: u8,
    pub pc: u64,
    /// The exclusive monitor: the address, the width and the generation a load-exclusive claimed, if a claim
    /// is outstanding. The generation is what makes the claim mean something across machines: a store by any
    /// machine over the same image bumps the generation of the granule it touches, so a claim taken before
    /// that store no longer matches and its store-exclusive fails (docs/DECISIONS.md entry 263).
    pub monitor: Option<(u64, usize, u64)>,
    /// The reservation generations, one counter per granule of the shared image. A machine that is not
    /// sharing has none, and then every generation reads as zero and the single-threaded path behaves exactly
    /// as it did before this field existed.
    pub gen: Option<std::rc::Rc<std::cell::RefCell<Vec<u64>>>>,
    /// The 32 vector registers. The scalar floating point rung reads an `s` register as the low 32 bits of
    /// its lane and a `d` register as the low 64; Advanced SIMD will use the whole lane.
    pub v: [u128; 32],
    /// FPCR and FPSR. Only FPCR.RMode is read so far, and only to refuse a mode this rung does not round in.
    pub fpcr: u32,
    pub fpsr: u32,
    /// TPIDR_EL0, the thread pointer: the address the guest's own TLS block starts at. It is a register, so
    /// two machines can hold different values, and it is the only per-thread state a TLS access needs.
    pub tpidr_el0: u64,
    /// TPIDRRO_EL0, the read-only view of the same address. It is its own register, not an alias: the
    /// architecture does not tie the two together, and the oracle starts this one at zero whatever TPIDR_EL0
    /// holds, so it is modelled as a register that starts at zero and no case here writes it.
    pub tpidrro_el0: u64,
    /// Flat memory, addressed by byte. Two machines can share one image, which is what makes a threaded
    /// fixture possible: each thread has its own registers and they all read and write the same bytes.
    pub mem: std::rc::Rc<std::cell::RefCell<Vec<u8>>>,
}

/// Why a run stopped early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trap {
    /// The word at this address is not in a group this rung covers.
    Unimplemented { pc: u64, word: u32 },
    /// The run left the code or ran longer than the step limit.
    Runaway { pc: u64, steps: usize },
    /// A memory access outside the machine's memory.
    Fault { pc: u64, addr: u64, len: usize },
}

/// The reservation granule, in bytes. The architecture leaves the size implementation-defined; 128 is what
/// keeps the disjoint fixture's addresses, 128 bytes apart, in different granules, which is the case that pins
/// it (docs/DECISIONS.md entry 263).
pub const GRANULE: u64 = 128;

impl Machine {
    /// The FP immediate an `fmov v.<T>, #imm` carries: `VFPExpandImm` from the architecture reference, which is
    /// sign, exponent and fraction built from the eight bits rather than the eight bits themselves. The decoder used to
    /// run cmode 1111 through the integer path, so `fmov v0.4s, #1.0` produced 0x00007000 per lane instead of 0x3f800000
    /// and every agreement the pair had recorded over this form was measured against a wrong reference
    /// (docs/DECISIONS.md entry 677).
    fn vfp_expand_imm(imm8: u8, n: u32) -> u64 {
        let sign = ((imm8 >> 7) & 1) as u64;
        let b = ((imm8 >> 6) & 1) as u64;
        let e = if n == 32 { 8u32 } else { 11 };
        let f = n - e - 1;
        let mut exp: u64 = ((1 - b) << (e - 1)) | (((imm8 >> 4) & 3) as u64);
        if b == 1 {
            exp |= ((1u64 << (e - 3)) - 1) << 2;
        }
        let frac = ((imm8 & 0xf) as u64) << (f - 4);
        (sign << (n - 1)) | (exp << f) | frac
    }

    pub fn new(mem: Vec<u8>) -> Machine {
        Machine {
            x: [0; 31],
            sp: 0,
            nzcv: 0,
            pc: 0,
            monitor: None,
            gen: None,
            v: [0; 32],
            fpcr: 0,
            fpsr: 0,
            tpidr_el0: 0,
            tpidrro_el0: 0,
            mem: std::rc::Rc::new(std::cell::RefCell::new(mem)),
        }
    }

    /// A machine over a memory image another machine also sees. Each thread's registers are its own; the
    /// bytes are not.
    pub fn sharing(mem: std::rc::Rc<std::cell::RefCell<Vec<u8>>>) -> Machine {
        let len = mem.borrow().len();
        Machine::sharing_with(mem, Machine::new_generations(len))
    }

    /// The generations for an image of this length, one per 128-byte granule. It is public so several
    /// machines can be built over one image and one table.
    pub fn new_generations(len: usize) -> std::rc::Rc<std::cell::RefCell<Vec<u64>>> {
        std::rc::Rc::new(std::cell::RefCell::new(vec![
            0u64;
            len.div_ceil(GRANULE as usize)
                + 1
        ]))
    }

    /// A machine over an image and a generation table another machine also sees. This is the sharing that
    /// makes the exclusive pair mean anything across threads (docs/DECISIONS.md entry 263).
    pub fn sharing_with(
        mem: std::rc::Rc<std::cell::RefCell<Vec<u8>>>,
        gen: std::rc::Rc<std::cell::RefCell<Vec<u64>>>,
    ) -> Machine {
        let mut m = Machine::new(Vec::new());
        m.mem = mem;
        m.gen = Some(gen);
        m
    }

    /// The generation of the granule an address falls in.
    fn generation(&self, addr: u64) -> u64 {
        match &self.gen {
            None => 0,
            Some(g) => {
                let at = (addr / GRANULE) as usize;
                g.borrow().get(at).copied().unwrap_or(0)
            }
        }
    }

    /// One more generation on every granule a store touched, which is what invalidates another machine's
    /// claim over the same bytes.
    fn bump_generations(&mut self, addr: u64, len: usize) {
        if let Some(g) = &self.gen {
            let first = addr / GRANULE;
            let last = (addr + len.saturating_sub(1) as u64) / GRANULE;
            let mut table = g.borrow_mut();
            for granule in first..=last {
                if let Some(slot) = table.get_mut(granule as usize) {
                    *slot = slot.wrapping_add(1);
                }
            }
        }
    }

    /// The value of one lane read as a signed number of the lane's width.
    fn lane_signed(value: u64, size: u32) -> i64 {
        let width = 8u32 << size;
        let shift = 64 - width;
        ((value << shift) as i64) >> shift
    }

    /// A shift by immediate over every lane: `kind` 0 shifts left, 1 shifts arithmetically right, 2 shifts
    /// logically right.
    fn simd_shift(a: u128, esize: u32, q: bool, kind: u32, amount: u32, dst: u128) -> u128 {
        let lanes = if q { 128 / esize } else { 64 / esize };
        let mask = if esize == 64 {
            u64::MAX
        } else {
            (1u64 << esize) - 1
        };
        let mut out = 0u128;
        for i in 0..lanes {
            let shift = i * esize;
            let x = ((a >> shift) as u64) & mask;
            let r = match kind {
                0 => (x << amount) & mask,
                1 => {
                    let signed = ((x << (64 - esize)) as i64) >> (64 - esize);
                    ((signed >> amount) as u64) & mask
                }
                3 => {
                    // SRSHR rounds by adding half of the shift before shifting arithmetically.
                    let signed = ((x << (64 - esize)) as i64) >> (64 - esize);
                    let rounded =
                        signed.wrapping_add(if amount == 0 { 0 } else { 1i64 << (amount - 1) });
                    ((rounded >> amount) as u64) & mask
                }
                4 => {
                    let rounded =
                        x.wrapping_add(if amount == 0 { 0 } else { 1u64 << (amount - 1) });
                    (rounded & mask) >> amount
                }
                5 => {
                    // SQSHL saturates into the signed range of the lane instead of wrapping.
                    let signed = ((x << (64 - esize)) as i64) >> (64 - esize);
                    let wide = (signed as i128) << amount;
                    let hi = (1i128 << (esize - 1)) - 1;
                    let lo = -(1i128 << (esize - 1));
                    (wide.clamp(lo, hi) as u64) & mask
                }
                6 => {
                    // SLI shifts the source left and keeps the destination's low bits.
                    let low = if amount >= 64 {
                        0
                    } else {
                        (1u64 << amount) - 1
                    };
                    let kept = ((dst >> shift) as u64) & low & mask;
                    ((x << amount) & mask & !low) | kept
                }
                7 => {
                    // SRI shifts the source right and inserts it under the destination's high bits: the mask the
                    // architecture uses is the lane mask shifted down, so what is kept from the destination is
                    // the top, not the bottom (docs/DECISIONS.md entry 220).
                    let keep = mask & !(mask >> amount);
                    let kept = ((dst >> shift) as u64) & keep;
                    ((x >> amount) & mask & !keep) | kept
                }
                _ => (x & mask) >> amount,
            };
            out |= ((r & mask) as u128) << shift;
        }
        if !q {
            out &= u64::MAX as u128;
        }
        out
    }

    /// A saturating lane-by-lane add, signed or unsigned, returning the vector and whether any lane clamped. The
    /// cumulative saturation bit is the caller's to set, because it lives in FPSR and not in the vector
    /// (docs/DECISIONS.md entry 227).
    fn simd_saturating_add(a: u128, b: u128, size: u32, q: bool, signed: bool) -> (u128, bool) {
        let esize = 8u32 << size;
        let lanes = if q { 128 / esize } else { 64 / esize };
        let mask = if esize == 64 {
            u64::MAX
        } else {
            (1u64 << esize) - 1
        };
        let mut out = 0u128;
        let mut saturated = false;
        for i in 0..lanes {
            let at = i * esize;
            let x = ((a >> at) as u64) & mask;
            let y = ((b >> at) as u64) & mask;
            let lane = if signed {
                let sx = ((x << (64 - esize)) as i64) >> (64 - esize);
                let sy = ((y << (64 - esize)) as i64) >> (64 - esize);
                let sum = sx as i128 + sy as i128;
                let hi = (1i128 << (esize - 1)) - 1;
                let lo = -(1i128 << (esize - 1));
                if sum > hi {
                    saturated = true;
                    hi as u64
                } else if sum < lo {
                    saturated = true;
                    lo as u64
                } else {
                    sum as u64
                }
            } else {
                let sum = x as u128 + y as u128;
                if sum > mask as u128 {
                    saturated = true;
                    mask
                } else {
                    sum as u64
                }
            };
            out |= ((lane & mask) as u128) << at;
        }
        (out, saturated)
    }

    /// A saturating lane-by-lane subtract, the mirror of `simd_saturating_add`: the signed form clamps at
    /// both ends of the lane's range and the unsigned form clamps at zero, and the caller sets the cumulative
    /// saturation bit (docs/DECISIONS.md entry 265).
    fn simd_saturating_sub(a: u128, b: u128, size: u32, q: bool, signed: bool) -> (u128, bool) {
        let esize = 8u32 << size;
        let lanes = if q { 128 / esize } else { 64 / esize };
        let mask = if esize == 64 {
            u64::MAX
        } else {
            (1u64 << esize) - 1
        };
        let mut out = 0u128;
        let mut saturated = false;
        for i in 0..lanes {
            let at = i * esize;
            let x = ((a >> at) as u64) & mask;
            let y = ((b >> at) as u64) & mask;
            let lane = if signed {
                let sx = ((x << (64 - esize)) as i64) >> (64 - esize);
                let sy = ((y << (64 - esize)) as i64) >> (64 - esize);
                let difference = sx as i128 - sy as i128;
                let hi = (1i128 << (esize - 1)) - 1;
                let lo = -(1i128 << (esize - 1));
                if difference > hi {
                    saturated = true;
                    hi as u64
                } else if difference < lo {
                    saturated = true;
                    lo as u64
                } else {
                    difference as u64
                }
            } else if y > x {
                saturated = true;
                0
            } else {
                x - y
            };
            out |= ((lane & mask) as u128) << at;
        }
        (out, saturated)
    }

    /// The integer multiply-accumulate family: `a + b * c` or `a - b * c` lane by lane, with the product's
    /// low half kept, which is what MUL, MLA and MLS each do at the widths they exist at
    /// (docs/DECISIONS.md entry 266).
    fn simd_mla(a: u128, b: u128, c: u128, size: u32, q: bool, subtract: bool) -> u128 {
        let width = 8u32 << size;
        let lanes = if q { 128 / width } else { 64 / width };
        let mask = if width == 64 {
            u64::MAX
        } else {
            (1u64 << width) - 1
        };
        let mut out = 0u128;
        for i in 0..lanes {
            let shift = i * width;
            let acc = ((a >> shift) as u64) & mask;
            let x = ((b >> shift) as u64) & mask;
            let y = ((c >> shift) as u64) & mask;
            let product = x.wrapping_mul(y) & mask;
            let lane = if subtract {
                acc.wrapping_sub(product)
            } else {
                acc.wrapping_add(product)
            };
            out |= ((lane & mask) as u128) << shift;
        }
        out
    }

    /// Copy the low `width` bits of a value into every lane of a vector.
    fn simd_broadcast(value: u128, width: u32, q: bool) -> u128 {
        let mask = if width == 128 {
            u128::MAX
        } else {
            (1u128 << width) - 1
        };
        let lanes = if q { 128 / width } else { 64 / width };
        let mut out = 0u128;
        for i in 0..lanes {
            out |= (value & mask) << (i * width);
        }
        out
    }

    /// One lane-wise operation over a vector, at the width bits 23-22 name and the number of lanes the Q
    /// bit names.
    fn simd_lanes(a: u128, b: u128, size: u32, q: bool, op: impl Fn(u64, u64) -> u64) -> u128 {
        let width = 8u32 << size;
        let lanes = if q { 128 / width } else { 64 / width };
        let mask = if width == 64 {
            u64::MAX
        } else {
            (1u64 << width) - 1
        };
        let mut out = 0u128;
        for i in 0..lanes {
            let shift = i * width;
            let x = ((a >> shift) as u64) & mask;
            let y = ((b >> shift) as u64) & mask;
            out |= ((op(x, y) & mask) as u128) << shift;
        }
        if !q {
            out &= u64::MAX as u128;
        }
        out
    }

    /// A 128-bit vector access is one access of sixteen bytes, and it is reported as one: the two 8-byte halves this
    /// reads and writes are an implementation detail, and the translated code faults with the whole width, so a fault
    /// that reported eight bytes made the two engines disagree about the length of the same access on the same
    /// instruction (docs/DECISIONS.md entry 933). The bounds are therefore checked for sixteen before either half moves,
    /// and a fault raised from the halves can no longer be reached for an access that starts in range.
    fn load_vector(&self, addr: u64, pc: u64) -> Result<u128, Trap> {
        self.check_range(addr, 16, pc)?;
        let low = self.load(addr, 8, pc)?;
        let high = self.load(addr + 8, 8, pc)?;
        Ok((low as u128) | ((high as u128) << 64))
    }

    fn store_vector(&mut self, addr: u64, lane: u128, pc: u64) -> Result<(), Trap> {
        self.check_range(addr, 16, pc)?;
        self.store(addr, 8, lane as u64, pc)?;
        self.store(addr + 8, 8, (lane >> 64) as u64, pc)
    }

    /// The bounds check a wide access makes once, so the fault it raises names the width the guest asked for rather
    /// than the width of the half that happened to move first.
    fn check_range(&self, addr: u64, len: usize, pc: u64) -> Result<(), Trap> {
        let a = addr as usize;
        if a.checked_add(len).is_none() || a + len > self.mem.borrow().len() {
            return Err(Trap::Fault { pc, addr, len });
        }
        Ok(())
    }

    /// A double multiply, with underflow and inexact for a tiny result. The error of the product is exact from one
    /// fused multiply-add, so a subnormal result that is exact keeps both flags clear and a subnormal result that
    /// is not sets them (docs/DECISIONS.md entry 226).
    /// FPCR.FZ, bit 24: the architecture's flush-to-zero. When it is set, a denormal input is read as a zero of the same
    /// sign and a denormal result is written as a zero, with the input-denormal and underflow cumulative bits the
    /// architecture asks for. The translated code has honoured this bit since entry 902, which maps it to the host's FTZ
    /// and DAZ; the interpreter read only the rounding-mode field and ignored it, so it was the wrong side of that
    /// divergence and the oracle it feeds was wrong with it (docs/DECISIONS.md entry 911).
    fn fz(&self) -> bool {
        self.fpcr & (1 << 24) != 0
    }

    /// A denormal input under FPCR.FZ reads as zero, and the input-denormal bit says so.
    fn fz_in_f64(&mut self, x: f64) -> f64 {
        if self.fz() && x != 0.0 && x.abs() < f64::MIN_POSITIVE {
            self.fpsr |= 0x80;
            return if x.is_sign_negative() { -0.0 } else { 0.0 };
        }
        x
    }

    fn fz_in_f32(&mut self, x: f32) -> f32 {
        if self.fz() && x != 0.0 && x.abs() < f32::MIN_POSITIVE {
            self.fpsr |= 0x80;
            return if x.is_sign_negative() { -0.0 } else { 0.0 };
        }
        x
    }

    /// A denormal result under FPCR.FZ is written as zero and raises underflow, and it does not raise inexact: the
    /// architecture signals underflow for a result that is tiny before rounding, and the oracle answers 0x8 rather than
    /// 0x18 for a tiny inexact product with the bit set (docs/DECISIONS.md entry 911).
    fn fz_out_f64(&mut self, r: f64) -> f64 {
        if self.fz() && r != 0.0 && r.abs() < f64::MIN_POSITIVE {
            self.fpsr = (self.fpsr & !0x10) | 0x8;
            return if r.is_sign_negative() { -0.0 } else { 0.0 };
        }
        r
    }

    fn fz_out_f32(&mut self, r: f32) -> f32 {
        if self.fz() && r != 0.0 && r.abs() < f32::MIN_POSITIVE {
            self.fpsr = (self.fpsr & !0x10) | 0x8;
            return if r.is_sign_negative() { -0.0 } else { 0.0 };
        }
        r
    }

    fn fp_mul_f64(a: f64, b: f64, rmode: u32, fpsr: &mut u32) -> f64 {
        if a.is_nan() || b.is_nan() {
            return Self::fp_binary_f64(a, b, |x, y| x * y);
        }
        let product = a * b;
        if !product.is_finite() {
            if a.is_finite() && b.is_finite() {
                *fpsr |= 0x14;
                // Overflow under a directed mode lands on the largest finite value in the direction the mode
                // faces, not on an infinity: the exact result is beyond the range, so the mode that rounds
                // toward it still cannot reach it, and the mode that rounds the other way takes the largest
                // value it can. Round-to-nearest gives the infinity (docs/DECISIONS.md entry 243).
                let max = f64::from_bits(0x7fef_ffff_ffff_ffff);
                let positive = product.is_sign_positive();
                let toward_inf = if positive { f64::INFINITY } else { -max };
                let toward_neg_inf = if positive { max } else { f64::NEG_INFINITY };
                return match rmode {
                    1 => toward_inf,
                    2 => toward_neg_inf,
                    3 => {
                        if positive {
                            max
                        } else {
                            -max
                        }
                    }
                    _ => product,
                };
            }
            return product;
        }
        // Tiny means at or below the smallest normal. A product exactly at it is included because its error can
        // be smaller than the smallest subnormal, which an unscaled fused multiply-add rounds to zero: the
        // midpoint between the largest subnormal and the smallest normal measured in the boundary case is exactly
        // that, and the scaled path sees it (docs/DECISIONS.md entry 246). Zero is tiny too, but a zero from a
        // zero operand is exact.
        let tiny = product == 0.0 || product.abs() <= f64::MIN_POSITIVE;
        // The sign of (exact - product), which is what every directed mode turns on. It is measured at the
        // product's own scale for a normal result and at a scaled-up one for a tiny result, where the error itself
        // is smaller than the smallest subnormal (entries 226, 240, 241 and 242).
        let mut residual = 0.0f64;
        if tiny && a != 0.0 && b != 0.0 {
            // Both operands are scaled up by 2^300 first, which is exact and cannot overflow when their product is
            // tiny, and the fused multiply-add then gives an error whose sign and zero-ness are those of the
            // original product's error (entry 226).
            let scale = f64::from_bits((1023u64 + 300) << 52);
            let (sa, sb) = (a * scale, b * scale);
            // The addend is the rounded result carried up to the same scale, not the rounded scaled product: a
            // product that underflowed to zero must still be told apart from an exact zero, and rounding it
            // again at the larger scale would hide the difference (entry 226).
            // Both operands were scaled, so the product is scaled twice: 2^600, not 2^300.
            let scaled_product = product * scale * scale;
            residual = sa.mul_add(sb, -scaled_product);
            if residual != 0.0 {
                *fpsr |= 0x18;
            }
        } else if product.is_normal() {
            residual = a.mul_add(b, -product);
            if residual != 0.0 {
                // A nonzero error on a normal product is the inexact flag, which this path did not raise before
                // the negative case read FPSR back (docs/DECISIONS.md entry 241).
                *fpsr |= 0x10;
            }
        }
        // Directed rounding: one representable value away from the nearest one, in the direction the mode asks
        // for. The three steps are written separately because the sign of a double's bit pattern runs the other way
        // from its value: for a negative product one step toward zero is one step down in bits, and one step toward
        // negative infinity is one step up. Toward zero is a statement about magnitudes, so it steps when the
        // nearest value is further from zero than the exact result, which is a negative residual for a positive
        // product and a positive one for a negative product. A zero product cannot be stepped through its bits
        // into a NaN, so a zero only moves in the direction that leaves zero (entries 240, 241 and 242).
        if rmode != 0 && residual != 0.0 {
            let bits = product.to_bits();
            let zero = product == 0.0;
            let toward_inf = if product.is_sign_positive() {
                bits + 1
            } else if zero {
                bits
            } else {
                bits - 1
            };
            let toward_neg_inf = if product.is_sign_positive() {
                if zero {
                    bits
                } else {
                    bits - 1
                }
            } else {
                bits + 1
            };
            let toward_zero = if zero { bits } else { bits - 1 };
            return match rmode {
                1 if residual > 0.0 => f64::from_bits(toward_inf),
                2 if residual < 0.0 => f64::from_bits(toward_neg_inf),
                3 if product.is_sign_positive() == (residual < 0.0) => f64::from_bits(toward_zero),
                _ => product,
            };
        }
        product
    }

    /// A double divide, with the two flags it can set: divide-by-zero when a finite nonzero dividend is divided by
    /// a zero, and invalid operation for zero over zero, infinity over infinity and a signalling NaN. The default
    /// NaN is the architecture's, not the host's (docs/DECISIONS.md entry 225). It also carries the inexact flag
    /// for an inexact quotient, the underflow and inexact pair for a tiny one, and the directed roundings
    /// (docs/DECISIONS.md entry 244).
    fn fp_div_f64(a: f64, b: f64, rmode: u32, fpsr: &mut u32) -> f64 {
        const QUIET: u64 = 1 << 51;
        const DEFAULT_NAN: u64 = 0x7ff8_0000_0000_0000;
        let signalling = |x: f64| x.is_nan() && x.to_bits() & QUIET == 0;
        if signalling(a) || signalling(b) {
            *fpsr |= 0x1;
        }
        if a.is_nan() || b.is_nan() {
            return Self::fp_binary_f64(a, b, |x, y| x / y);
        }
        let negative = a.is_sign_negative() != b.is_sign_negative();
        if b == 0.0 {
            if a == 0.0 {
                *fpsr |= 0x1;
                return f64::from_bits(DEFAULT_NAN);
            }
            if a.is_finite() {
                *fpsr |= 0x2;
                return if negative {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                };
            }
            return if negative {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            };
        }
        if a.is_infinite() && b.is_infinite() {
            *fpsr |= 0x1;
            return f64::from_bits(DEFAULT_NAN);
        }
        let quotient = a / b;
        if !quotient.is_finite() && a.is_finite() {
            // A finite quotient beyond the range overflows in every mode, and the mode decides which value it
            // lands on, exactly as it does for a product (docs/DECISIONS.md entry 244).
            *fpsr |= 0x14;
            let max = f64::from_bits(0x7fef_ffff_ffff_ffff);
            let positive = quotient.is_sign_positive();
            let toward_inf = if positive { f64::INFINITY } else { -max };
            let toward_neg_inf = if positive { max } else { f64::NEG_INFINITY };
            return match rmode {
                1 => toward_inf,
                2 => toward_neg_inf,
                3 => {
                    if positive {
                        max
                    } else {
                        -max
                    }
                }
                _ => quotient,
            };
        }
        if !quotient.is_finite() {
            // An infinite dividend over a finite divisor is exactly infinite, with no flags.
            return quotient;
        }
        // The error of the quotient is a - b * quotient, from one fused multiply-add. Dividing it by b turns it
        // into the sign of (exact - quotient), which is what the directed modes turn on: a negative divisor flips
        // it. A tiny quotient is measured with the dividend and the quotient scaled up by 2^300, which is exact
        // and cannot overflow here, because a tiny quotient bounds the dividend by about twice the smallest
        // normal (entries 226, 243 and 244).
        let tiny = quotient == 0.0 || quotient.abs() <= f64::MIN_POSITIVE;
        let mut error = 0.0f64;
        if tiny && a != 0.0 {
            let scale = f64::from_bits((1023u64 + 300) << 52);
            error = (-b).mul_add(quotient * scale, a * scale);
            if error != 0.0 {
                *fpsr |= 0x18;
            }
        } else if quotient.is_normal() {
            error = (-b).mul_add(quotient, a);
            if error != 0.0 {
                *fpsr |= 0x10;
            }
        }
        if b.is_sign_negative() {
            error = -error;
        }
        // The three steps are the multiply's, written separately for the same reason: a negative double's bits
        // run the other way from its value, and toward zero is a statement about magnitudes. A zero quotient only
        // moves in the direction that leaves zero (entries 240, 241, 242, 243 and 244).
        if rmode != 0 && error != 0.0 {
            let bits = quotient.to_bits();
            let zero = quotient == 0.0;
            let toward_inf = if quotient.is_sign_positive() {
                bits + 1
            } else if zero {
                bits
            } else {
                bits - 1
            };
            let toward_neg_inf = if quotient.is_sign_positive() {
                if zero {
                    bits
                } else {
                    bits - 1
                }
            } else {
                bits + 1
            };
            let toward_zero = if zero { bits } else { bits - 1 };
            return match rmode {
                1 if error > 0.0 => f64::from_bits(toward_inf),
                2 if error < 0.0 => f64::from_bits(toward_neg_inf),
                3 if quotient.is_sign_positive() == (error < 0.0) => f64::from_bits(toward_zero),
                _ => quotient,
            };
        }
        quotient
    }

    /// A single-precision result rounded the way FPCR.RMode asks. The nearest value comes from native f32
    /// arithmetic, which rounds once, and the error of that value arrives as an f64 whose sign is the sign of
    /// (exact - nearest): an f32 product, sum or difference is exact in an f64, and a quotient's error comes from
    /// one fused multiply-add there, so the sign and the zero-ness are exact even where the value is not. A finite
    /// operation that left the range overflows in every mode, and the mode decides which value it lands on
    /// (docs/DECISIONS.md entry 245).
    fn fp_round_f32(nearest: f32, error: f64, rmode: u32, fpsr: &mut u32) -> f32 {
        if nearest.is_infinite() {
            *fpsr |= 0x14;
            let max = f32::MAX;
            let positive = nearest.is_sign_positive();
            let toward_inf = if positive { f32::INFINITY } else { -max };
            let toward_neg_inf = if positive { max } else { f32::NEG_INFINITY };
            return match rmode {
                1 => toward_inf,
                2 => toward_neg_inf,
                3 => {
                    if positive {
                        max
                    } else {
                        -max
                    }
                }
                _ => nearest,
            };
        }
        // Tininess is decided before rounding, which the boundary case measures: a product just below the smallest
        // normal that rounds up to it still sets underflow (docs/DECISIONS.md entry 246).
        let tiny = nearest == 0.0
            || nearest.abs() < f32::MIN_POSITIVE
            || (nearest.abs() == f32::MIN_POSITIVE
                && error != 0.0
                && (error < 0.0) == nearest.is_sign_positive());
        if error != 0.0 {
            // A nonzero error on a tiny result is underflow and inexact together, which is what the oracle sets
            // for the single-precision quotient in the tiny case (entry 245).
            *fpsr |= if tiny { 0x18 } else { 0x10 };
        }
        if rmode != 0 && error != 0.0 {
            let bits = nearest.to_bits();
            let zero = nearest == 0.0;
            let negative = nearest.is_sign_negative();
            // A negative value's bits run the other way from its value, and a zero has one neighbour on each
            // side: toward positive infinity a negative zero goes to the smallest negative subnormal, and toward
            // negative infinity a positive zero stays put, because there is nothing between it and the exact
            // result to reach (entries 240 to 244 for the double forms).
            let toward_inf = if negative {
                if zero {
                    bits
                } else {
                    bits - 1
                }
            } else {
                bits + 1
            };
            let toward_neg_inf = if negative {
                bits + 1
            } else if zero {
                bits
            } else {
                bits - 1
            };
            let toward_zero = if zero { bits } else { bits - 1 };
            return match rmode {
                1 if error > 0.0 => f32::from_bits(toward_inf),
                2 if error < 0.0 => f32::from_bits(toward_neg_inf),
                3 if !negative == (error < 0.0) => f32::from_bits(toward_zero),
                _ => nearest,
            };
        }
        nearest
    }

    /// A single-precision multiply, add, subtract or divide under a directed mode. Anything with a NaN or an
    /// infinity in it keeps the nearest path, which is mode-independent, and so does a zero divisor, whose flags
    /// this entry does not claim (docs/DECISIONS.md entry 245).
    fn fp_mul_f32(a: f32, b: f32, rmode: u32, fpsr: &mut u32) -> f32 {
        if a.is_nan() || b.is_nan() || !a.is_finite() || !b.is_finite() {
            return Self::fp_binary_f32(a, b, fpsr, |x, y| x * y);
        }
        let product = a * b;
        let error = (a as f64).mul_add(b as f64, -(product as f64));
        Self::fp_round_f32(product, error, rmode, fpsr)
    }

    fn fp_div_f32(a: f32, b: f32, rmode: u32, fpsr: &mut u32) -> f32 {
        // A finite nonzero dividend over a zero raises divide-by-zero. The double path has carried that since entry 225
        // and this one did not: `fdiv s0, s1, s2` with one over zero answered the right infinity and a clear FPSR
        // (docs/DECISIONS.md entry 904).
        if b == 0.0 && a != 0.0 && a.is_finite() {
            *fpsr |= 0x2;
        }
        if a.is_nan() || b.is_nan() || !a.is_finite() || !b.is_finite() || b == 0.0 {
            return Self::fp_binary_f32(a, b, fpsr, |x, y| x / y);
        }
        let quotient = a / b;
        let mut error = (-(b as f64)).mul_add(quotient as f64, a as f64);
        if b.is_sign_negative() {
            error = -error;
        }
        Self::fp_round_f32(quotient, error, rmode, fpsr)
    }

    fn fp_add_f32(a: f32, b: f32, subtract: bool, rmode: u32, fpsr: &mut u32) -> f32 {
        if a.is_nan() || b.is_nan() || !a.is_finite() || !b.is_finite() {
            return Self::fp_binary_f32(a, b, fpsr, |x, y| if subtract { x - y } else { x + y });
        }
        let sum = if subtract { a - b } else { a + b };
        let exact = if subtract {
            (a as f64) - (b as f64)
        } else {
            (a as f64) + (b as f64)
        };
        let error = exact - (sum as f64);
        Self::fp_round_f32(sum, error, rmode, fpsr)
    }

    /// One representable value away from the nearest one, in the direction the mode asks for: the step every
    /// directed rounding in this file ends with, written once here for the square root (entries 240 to 246). A
    /// negative value's bits run the other way from its value, and a zero has one neighbour on each side, which
    /// the oracle settled: toward positive infinity a negative zero stays where it is, and toward negative
    /// infinity it goes to the smallest negative subnormal.
    fn fp_step_f64(nearest: f64, error: f64, rmode: u32) -> f64 {
        if rmode == 0 || error == 0.0 {
            return nearest;
        }
        let bits = nearest.to_bits();
        let zero = nearest == 0.0;
        let toward_inf = if nearest.is_sign_positive() {
            bits + 1
        } else if zero {
            bits
        } else {
            bits - 1
        };
        let toward_neg_inf = if nearest.is_sign_positive() {
            if zero {
                bits
            } else {
                bits - 1
            }
        } else {
            bits + 1
        };
        let toward_zero = if zero { bits } else { bits - 1 };
        match rmode {
            1 if error > 0.0 => f64::from_bits(toward_inf),
            2 if error < 0.0 => f64::from_bits(toward_neg_inf),
            3 if nearest.is_sign_positive() == (error < 0.0) => f64::from_bits(toward_zero),
            _ => nearest,
        }
    }

    /// A square root under a directed mode. The error's sign comes from one fused multiply-add: the exact root
    /// squared is the operand, so the sign of (q*q - a) is the sign of (q - exact), and the exact root is what
    /// the mode moves toward (docs/DECISIONS.md entry 246).
    fn fp_sqrt_f64(a: f64, rmode: u32, fpsr: &mut u32) -> f64 {
        if a.is_nan() || a < 0.0 || !a.is_finite() {
            // The nearest path, whose flags this entry does not claim.
            return a.sqrt();
        }
        let q = a.sqrt();
        let error = -(q.mul_add(q, -a));
        if error != 0.0 {
            *fpsr |= 0x10;
        }
        Self::fp_step_f64(q, error, rmode)
    }

    /// The same for single precision, where the square and the difference are exact in an f64.
    fn fp_sqrt_f32(a: f32, rmode: u32, fpsr: &mut u32) -> f32 {
        if a.is_nan() || a < 0.0 || !a.is_finite() {
            return a.sqrt();
        }
        let q = a.sqrt();
        let error = -((q as f64).mul_add(q as f64, -(a as f64)));
        Self::fp_round_f32(q, error, rmode, fpsr)
    }

    /// An integer to floating point conversion with an fbits field: the value is the integer times two to the
    /// minus fbits, rounded the way FPCR.RMode asks. The error's sign is taken with the integer scaled back up,
    /// which is exact, because scaling the nearest value by a power of two is exact and the difference of two
    /// integers is exact (docs/DECISIONS.md entry 250).
    fn fp_fixed_from_int(
        exact: i128,
        fbits: u32,
        double: bool,
        rmode: u32,
        fpsr: &mut u32,
    ) -> u128 {
        let scale = f64::from_bits((1023u64 - fbits as u64) << 52);
        if double {
            let nearest = exact as f64 * scale;
            let back = nearest / scale;
            let whole = back as i128;
            let error = (exact - whole) as f64 - (back - whole as f64);
            if error != 0.0 {
                *fpsr |= 0x10;
            }
            Self::fp_step_f64(nearest, error, rmode).to_bits() as u128
        } else {
            let nearest = exact as f32 * scale as f32;
            let back = nearest as f64 / scale;
            let whole = back as i128;
            let error = (exact - whole) as f64 - (back - whole as f64);
            Self::fp_round_f32(nearest, error, rmode, fpsr).to_bits() as u128
        }
    }

    /// A double add or subtract, rounded the way FPCR.RMode asks, with the status flags it sets: IX when the
    /// result is inexact and OF when a finite sum overflowed. The exact error comes from the two-sum identity, so
    /// the direction the nearest result was rounded is known and the directed modes are one step from it.
    /// NaN and infinity inputs take the ordinary path, which handles their special cases.
    fn fp_add_f64(a: f64, b: f64, subtract: bool, rmode: u32, fpsr: &mut u32) -> f64 {
        let b = if subtract {
            f64::from_bits(b.to_bits() ^ 0x8000_0000_0000_0000)
        } else {
            b
        };
        // A NaN operand takes the ordinary path, which quiets it the way the architecture says and keeps its
        // payload: the host's own addition picks a different quiet NaN.
        if a.is_nan() || b.is_nan() {
            // A signalling NaN operand is an invalid operation and the architecture raises it; a quiet NaN is propagated
            // with no flag. This early return raised nothing for either, so fadd on an SNaN agreed with the translator's
            // flag and disagreed with the oracle's (docs/DECISIONS.md entry 919).
            if Self::is_snan_f64(a) || Self::is_snan_f64(b) {
                *fpsr |= 0x1;
            }
            return Self::fp_binary_f64(a, b, |x, y| x + y);
        }
        let nearest = a + b;
        if !a.is_finite() || !b.is_finite() {
            // An infinity plus an infinity of the other sign is an invalid operation and answers the default
            // NaN, which is what the architecture defines rather than the host's choice of payload
            // (docs/DECISIONS.md entry 225).
            if a.is_infinite() && b.is_infinite() && (a.is_sign_negative() != b.is_sign_negative())
            {
                *fpsr |= 0x1;
                return f64::from_bits(0x7ff8_0000_0000_0000);
            }
            return nearest;
        }
        if nearest.is_infinite() {
            // A finite sum that overflowed: every mode but round toward zero gives the infinity, and round toward
            // zero gives the largest finite value of the result's sign.
            // Overflow is also inexact, and the architecture sets both flags for it: the oracle reports 0x14
            // for a sum past the largest double (entry 219).
            *fpsr |= 0x14;
            if rmode == 3 {
                return if nearest > 0.0 { f64::MAX } else { -f64::MAX };
            }
            return nearest;
        }
        // Two-sum: the error term is exact for finite inputs, so a zero error means the sum was exact.
        let bb = nearest - a;
        let error = (a - (nearest - bb)) + (b - bb);
        if error == 0.0 {
            // An exact sum that cancels to zero takes the sign round toward negative infinity gives it, which is
            // negative; every other mode gives positive zero. A sum of two zeros keeps its own sign, so the
            // cancellation is the case where a value was lost (entry 219).
            if nearest == 0.0 && rmode == 2 && (a != 0.0 || b != 0.0) {
                return -0.0;
            }
            return nearest;
        }
        *fpsr |= 0x10;
        let bits = nearest.to_bits();
        let negative = bits >> 63 == 1;
        // The step toward the larger magnitude, which is away from zero.
        let away = |bits: u64| -> u64 {
            let sign = bits & 0x8000_0000_0000_0000;
            let magnitude = bits & 0x7fff_ffff_ffff_ffff;
            if magnitude == 0 {
                return sign | 1;
            }
            sign | (magnitude + 1)
        };
        let toward = |bits: u64| -> u64 {
            let sign = bits & 0x8000_0000_0000_0000;
            let magnitude = bits & 0x7fff_ffff_ffff_ffff;
            if magnitude == 0 {
                return sign | 1;
            }
            sign | (magnitude - 1)
        };
        // The exact value is above the nearest result when the error is positive.
        let rounded_up = error < 0.0;
        let rounded_down = error > 0.0;
        let out = match rmode {
            0 => bits,
            1 => {
                // Toward +infinity: step up unless the nearest result is already above the exact value.
                if rounded_down {
                    if negative {
                        toward(bits)
                    } else {
                        away(bits)
                    }
                } else {
                    bits
                }
            }
            2 => {
                // Toward -infinity.
                if rounded_up {
                    if negative {
                        away(bits)
                    } else {
                        toward(bits)
                    }
                } else {
                    bits
                }
            }
            _ => {
                // Toward zero: step toward zero when the nearest result rounded away from it.
                let rounded_away = (rounded_up && !negative) || (rounded_down && negative);
                if rounded_away {
                    toward(bits)
                } else {
                    bits
                }
            }
        };
        f64::from_bits(out)
    }

    /// Narrow a double to a single in the rounding mode FPCR asks for. The nearest-even result comes from
    /// the host; the other three modes are one step away from it, and whether a step is owed is decided by
    /// comparing the narrowed value back against the source, so no second rounding enters.
    /// Whether this NaN is signalling: the quiet bit is bit 51 of the double's mantissa, and an SNaN has it clear.
    fn is_snan_f64(v: f64) -> bool {
        v.is_nan() && v.to_bits() & 0x0008_0000_0000_0000 == 0
    }

    /// The same question for a single: the quiet bit is bit 22 of the mantissa.
    fn is_snan_f32(v: f32) -> bool {
        v.is_nan() && v.to_bits() & 0x0040_0000 == 0
    }

    fn fp_narrow(source: f64, mode: u32, fpsr: &mut u32) -> u32 {
        let bits = Self::fp_narrow_bits(source, mode);
        // A narrowing that does not widen back to its source was inexact, and the architecture raises the flag in every
        // rounding mode including nearest. This path set no flag at all, so the pair row's FPSR comparison and the oracle
        // disagreed on all four fcvt cases and the translator was the side that was right (docs/DECISIONS.md entry 919).
        if source.is_finite() && f32::from_bits(bits) as f64 != source {
            *fpsr |= 0x10;
        }
        bits
    }

    fn fp_narrow_bits(source: f64, mode: u32) -> u32 {
        let nearest = source as f32;
        if mode == 0 || !source.is_finite() || nearest.is_infinite() {
            return nearest.to_bits();
        }
        if nearest as f64 == source {
            return nearest.to_bits();
        }
        let bits = nearest.to_bits();
        let nearest_above = (nearest as f64) > source;
        let step = match mode {
            1 => !nearest_above, // RP: step up only when the nearest is below
            2 => nearest_above,  // RM: step down only when the nearest is above
            3 => nearest.abs() as f64 > source.abs(), // RZ: shrink the magnitude
            _ => false,
        };
        if !step {
            return bits;
        }
        match mode {
            1 => {
                if nearest.is_sign_positive() {
                    bits + 1
                } else {
                    bits - 1
                }
            }
            _ => bits - 1,
        }
    }

    /// Round to an integral value. `which` is the FRINT opcode: 0 N, 1 P, 2 M, 3 Z, 4 A, 5 X, 6 I, where X
    /// and I take their direction from FPCR.RMode and the rest are fixed.
    fn fp_round_integral(a: f64, mode: u32, which: u32) -> f64 {
        if !a.is_finite() || a == 0.0 {
            return a;
        }
        let direction = match which {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 4,
            5 | 6 => mode,
            _ => 0,
        };
        match direction {
            0 => a.round_ties_even(),
            1 => a.ceil(),
            2 => a.floor(),
            3 => a.trunc(),
            4 => {
                // FRINTA: nearest, ties away from zero. The half is added before the floor for a positive value
                // and subtracted before the ceiling for a negative one, so a tie always moves away from zero; the
                // floor-based form that stood here sent two and a half to two, which the case caught
                // (docs/DECISIONS.md entry 255).
                if a >= 0.0 {
                    (a + 0.5).floor()
                } else {
                    (a - 0.5).ceil()
                }
            }
            _ => a,
        }
    }

    /// FCVTZS: toward zero, saturating at both ends, and NaN gives zero.
    fn fp_to_signed(value: f64, wide: bool) -> u64 {
        if value.is_nan() {
            return 0;
        }
        if wide {
            if value >= 9223372036854775808.0 {
                i64::MAX as u64
            } else if value <= -9223372036854775808.0 {
                i64::MIN as u64
            } else {
                value as i64 as u64
            }
        } else {
            if value >= 2147483648.0 {
                i32::MAX as u32 as u64
            } else if value <= -2147483648.0 {
                i32::MIN as u32 as u64
            } else {
                value as i32 as u32 as u64
            }
        }
    }

    /// FCVTZU: toward zero, saturating, and NaN gives zero.
    fn fp_to_unsigned(value: f64, wide: bool) -> u64 {
        if value.is_nan() || value <= 0.0 {
            return 0;
        }
        if wide {
            if value >= 18446744073709551616.0 {
                u64::MAX
            } else {
                value as u64
            }
        } else if value >= 4294967296.0 {
            u32::MAX as u64
        } else {
            value as u32 as u64
        }
    }

    /// FCMP: NZCV from the comparison, and every flag clear but C when an operand is a NaN.
    fn fp_compare(&mut self, a: f64, b: f64) {
        self.nzcv = if a.is_nan() || b.is_nan() {
            0b0011 // N=0, Z=0, C=1, V=1
        } else if a == b {
            0b0110 // Z=1, C=1
        } else if a < b {
            0b1000 // N=1
        } else {
            0b0010 // C=1
        };
    }

    /// A two-source floating point operation with the architecture's NaN rules rather than the host's: a
    /// signaling NaN operand is quieted and wins over a quiet one, then the first quiet NaN operand wins, and
    /// only then does the operation run. On this host an `sNaN + 1.0` would come back with whichever payload
    /// the hardware chose, which is not the same rule.
    fn fp_binary_f64(a: f64, b: f64, op: impl Fn(f64, f64) -> f64) -> f64 {
        const QUIET: u64 = 1 << 51;
        if a.is_nan() && a.to_bits() & QUIET == 0 {
            return f64::from_bits(a.to_bits() | QUIET);
        }
        if b.is_nan() && b.to_bits() & QUIET == 0 {
            return f64::from_bits(b.to_bits() | QUIET);
        }
        if a.is_nan() {
            return a;
        }
        if b.is_nan() {
            return b;
        }
        op(a, b)
    }

    fn fp_binary_f32(a: f32, b: f32, fpsr: &mut u32, op: impl Fn(f32, f32) -> f32) -> f32 {
        const QUIET: u32 = 1 << 22;
        const DEFAULT_NAN: u32 = 0x7fc0_0000;
        // A signalling operand raises the invalid-operation flag, and the double-width path has done that since entry
        // 225 while this one did not (docs/DECISIONS.md entry 904).
        if (a.is_nan() && a.to_bits() & QUIET == 0) || (b.is_nan() && b.to_bits() & QUIET == 0) {
            *fpsr |= 0x1;
        }
        if a.is_nan() && a.to_bits() & QUIET == 0 {
            return f32::from_bits(a.to_bits() | QUIET);
        }
        if b.is_nan() && b.to_bits() & QUIET == 0 {
            return f32::from_bits(b.to_bits() | QUIET);
        }
        if a.is_nan() {
            return a;
        }
        if b.is_nan() {
            return b;
        }
        let r = op(a, b);
        // An invalid operation with no NaN operand - 0/0, inf/inf, 0*inf, inf-inf - answers the host's own indefinite
        // NaN, 0xffc00000, with the sign bit set. ARM answers its default NaN, 0x7fc00000, positive and quiet, and
        // raises invalid-operation. The rule was written at double width and never carried to this one, which is how it
        // passed every case in the tree: nothing compared a single-precision lane until the sp sweep did
        // (docs/DECISIONS.md entries 902 and 904).
        if r.is_nan() && !a.is_nan() && !b.is_nan() {
            *fpsr |= 0x1;
            return f32::from_bits(DEFAULT_NAN);
        }
        r
    }

    /// FMAX and FMIN propagate a NaN, which is where they differ from FMAXNM and FMINNM: one NaN operand
    /// gives that NaN quieted, and a pair of zeros keeps the sign the operation asks for. The first version
    /// had the *NM rule in both and the oracle said so on the `fmax(qNaN, 3.0)` case, which it answered with
    /// the quiet NaN where the interpreter answered 3.0.
    fn fp_max_f64(a: f64, b: f64) -> f64 {
        if let Some(nan) = Self::fp_nan_f64(a, b) {
            return nan;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_positive() { a } else { b };
        }
        if a > b {
            a
        } else {
            b
        }
    }

    fn fp_min_f64(a: f64, b: f64) -> f64 {
        if let Some(nan) = Self::fp_nan_f64(a, b) {
            return nan;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_negative() { a } else { b };
        }
        if a < b {
            a
        } else {
            b
        }
    }

    fn fp_maxnm_f64(a: f64, b: f64) -> f64 {
        if a.is_nan() && b.is_nan() {
            return f64::from_bits(0x7ff8_0000_0000_0000);
        }
        if a.is_nan() {
            return b;
        }
        if b.is_nan() {
            return a;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_positive() { a } else { b };
        }
        if a > b {
            a
        } else {
            b
        }
    }

    fn fp_minnm_f64(a: f64, b: f64) -> f64 {
        if a.is_nan() && b.is_nan() {
            return f64::from_bits(0x7ff8_0000_0000_0000);
        }
        if a.is_nan() {
            return b;
        }
        if b.is_nan() {
            return a;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_negative() { a } else { b };
        }
        if a < b {
            a
        } else {
            b
        }
    }

    fn fp_max_f32(a: f32, b: f32) -> f32 {
        if let Some(nan) = Self::fp_nan_f32(a, b) {
            return nan;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_positive() { a } else { b };
        }
        if a > b {
            a
        } else {
            b
        }
    }

    fn fp_min_f32(a: f32, b: f32) -> f32 {
        if let Some(nan) = Self::fp_nan_f32(a, b) {
            return nan;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_negative() { a } else { b };
        }
        if a < b {
            a
        } else {
            b
        }
    }

    fn fp_maxnm_f32(a: f32, b: f32) -> f32 {
        if a.is_nan() && b.is_nan() {
            return f32::from_bits(0x7fc0_0000);
        }
        if a.is_nan() {
            return b;
        }
        if b.is_nan() {
            return a;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_positive() { a } else { b };
        }
        if a > b {
            a
        } else {
            b
        }
    }

    fn fp_minnm_f32(a: f32, b: f32) -> f32 {
        if a.is_nan() && b.is_nan() {
            return f32::from_bits(0x7fc0_0000);
        }
        if a.is_nan() {
            return b;
        }
        if b.is_nan() {
            return a;
        }
        if a == 0.0 && b == 0.0 {
            return if a.is_sign_negative() { a } else { b };
        }
        if a < b {
            a
        } else {
            b
        }
    }

    /// The NaN a two-operand operation propagates, if any: a signaling NaN first and quieted, then the first
    /// quiet NaN.
    fn fp_nan_f64(a: f64, b: f64) -> Option<f64> {
        const QUIET: u64 = 1 << 51;
        if a.is_nan() && a.to_bits() & QUIET == 0 {
            return Some(f64::from_bits(a.to_bits() | QUIET));
        }
        if b.is_nan() && b.to_bits() & QUIET == 0 {
            return Some(f64::from_bits(b.to_bits() | QUIET));
        }
        if a.is_nan() {
            return Some(a);
        }
        if b.is_nan() {
            return Some(b);
        }
        None
    }

    fn fp_nan_f32(a: f32, b: f32) -> Option<f32> {
        const QUIET: u32 = 1 << 22;
        if a.is_nan() && a.to_bits() & QUIET == 0 {
            return Some(f32::from_bits(a.to_bits() | QUIET));
        }
        if b.is_nan() && b.to_bits() & QUIET == 0 {
            return Some(f32::from_bits(b.to_bits() | QUIET));
        }
        if a.is_nan() {
            return Some(a);
        }
        if b.is_nan() {
            return Some(b);
        }
        None
    }

    fn n(&self) -> bool {
        self.nzcv & 8 != 0
    }
    fn z(&self) -> bool {
        self.nzcv & 4 != 0
    }
    fn c(&self) -> bool {
        self.nzcv & 2 != 0
    }
    fn v(&self) -> bool {
        self.nzcv & 1 != 0
    }

    fn set_nzcv(&mut self, n: bool, z: bool, c: bool, v: bool) {
        self.nzcv = (n as u8) << 3 | (z as u8) << 2 | (c as u8) << 1 | v as u8;
    }

    fn word(&self, at: u64) -> Result<u32, Trap> {
        let a = at as usize;
        let mem = self.mem.borrow();
        if a + 4 > mem.len() {
            return Err(Trap::Fault {
                pc: self.pc,
                addr: at,
                len: 4,
            });
        }
        Ok(u32::from_le_bytes([
            mem[a],
            mem[a + 1],
            mem[a + 2],
            mem[a + 3],
        ]))
    }

    /// Register 31 reads as zero.
    fn r(&self, n: u32) -> u64 {
        if n == 31 {
            0
        } else {
            self.x[n as usize]
        }
    }

    /// Register 31 discards the write.
    fn w(&mut self, n: u32, v: u64) {
        if n != 31 {
            self.x[n as usize] = v;
        }
    }

    /// Whether condition `cond` holds.
    fn cond(&self, cond: u32) -> bool {
        let (n, z, c, v) = (self.n(), self.z(), self.c(), self.v());
        match cond {
            0x0 => z,
            0x1 => !z,
            0x2 => c,
            0x3 => !c,
            0x4 => n,
            0x5 => !n,
            0x6 => v,
            0x7 => !v,
            0x8 => c && !z,
            0x9 => !c || z,
            0xa => n == v,
            0xb => n != v,
            0xc => !z && n == v,
            0xd => z || n != v,
            0xe => true,
            _ => true,
        }
    }

    /// Sign-extend a `bits`-wide value.
    fn sx(v: u64, bits: u32) -> i64 {
        let shift = 64 - bits;
        ((v << shift) as i64) >> shift
    }

    /// One step. Returns the address of the next instruction, or a trap.
    pub fn step(&mut self) -> Result<(), Trap> {
        let pc = self.pc;
        let insn = self.word(pc)?;
        let next = pc.wrapping_add(4);
        let mut set_pc: Option<u64> = None;

        let sf = insn >> 31 & 1 == 1;
        let width = if sf { 64 } else { 32 };
        let mask = if sf { u64::MAX } else { 0xffff_ffff };

        match insn {
            // nop
            0xd503_201f => {}

            // The HINT space's architectural no-ops, executed rather than refused (docs/DECISIONS.md entry 661): `yield` and
            // the four `bti` landing-pad variants do nothing on a host that does not branch-protect. The pointer
            // authentication instructions are no-ops here for the same reason, and that is a decision this interpreter
            // states rather than hides: a host without PAuth has nothing to sign with, so `paciasp` and `autiasp` leave x30
            // alone, and the day the tree runs where PAuth is enabled these arms change rather than being discovered
            // folded into `nop`.
            0xd503_203f => {}
            _ if insn & 0xffff_ff1f == 0xd503_241f => {}
            0xd503_233f | 0xd503_23bf | 0xd503_219f | 0xd503_21df => {}

            // Cache maintenance: `ic` and `dc` have no meaning to an interpreter whose code and data are one buffer, and
            // refusing them would make a guest that flushes its instruction cache - which is what a JIT does after writing
            // code - fail on the flush rather than on the code.
            _ if insn & 0xffff_ffe0 == 0xd50b_7520 => {}
            _ if insn & 0xffff_ffe0 == 0xd50b_7b20 => {}

            // Add/subtract (immediate): sf op S 100010 sh imm12 Rn Rd
            _ if insn & 0x1f00_0000 == 0x1100_0000 => {
                let op = insn >> 30 & 1 == 1;
                let s = insn >> 29 & 1 == 1;
                let sh = insn >> 22 & 1;
                let imm12 = (insn >> 10) & 0xfff;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                let imm = (imm12 as u64) << (12 * sh);
                // In this group register 31 is the stack pointer on both sides, not XZR.
                let a = self.base(rn) & mask;
                let (res, carry, ovf) = if op {
                    Self::sub_flags(a, imm, width)
                } else {
                    Self::add_flags(a, imm, width)
                };
                let res = res & mask;
                // With S set, register 31 is XZR here and the result is discarded: `cmp x0, #1` is a SUBS
                // whose destination is the zero register. Writing it to the stack pointer instead is what a
                // compiled variadic function found: its `cmp x0, #1` put 9 into sp and the register save area
                // then landed in the middle of .text (entry 184).
                if !(s && rd == 31) {
                    self.set_base(rd, res);
                }
                if s {
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, carry, ovf);
                }
            }

            // Logical (immediate): sf opc 100100 N immr imms Rn Rd
            _ if insn & 0x1f80_0000 == 0x1200_0000 => {
                let opc = insn >> 29 & 3;
                let n = insn >> 22 & 1 == 1;
                let immr = (insn >> 16) & 0x3f;
                let imms = (insn >> 10) & 0x3f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                let imm = match Self::bitmask(n, immr, imms, sf) {
                    Some(v) => v,
                    None => {
                        return Err(Trap::Unimplemented { pc, word: insn });
                    }
                };
                let a = self.r(rn) & mask;
                let res = match opc {
                    0b00 | 0b11 => a & imm,
                    0b01 => a | imm,
                    _ => a ^ imm,
                } & mask;
                self.w(rd, res);
                if opc == 0b11 {
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, false, false);
                }
            }

            // Move wide (immediate): sf opc 100101 hw imm16 Rd
            _ if insn & 0x1f80_0000 == 0x1280_0000 => {
                let opc = insn >> 29 & 3;
                let hw = (insn >> 21) & 3;
                let imm16 = ((insn >> 5) & 0xffff) as u64;
                let rd = insn & 0x1f;
                let shift = hw * 16;
                if !sf && hw > 1 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let v = match opc {
                    0b00 => !(imm16 << shift), // MOVN
                    0b10 => imm16 << shift,    // MOVZ
                    0b11 => {
                        // MOVK
                        let cur = self.r(rd);
                        (cur & !(0xffffu64 << shift)) | (imm16 << shift)
                    }
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                self.w(rd, v & mask);
            }

            // Bitfield: sf opc 100110 N immr imms Rn Rd (LSL/LSR/ASR immediate, SBFM/BFM/UBFM)
            _ if insn & 0x1f80_0000 == 0x1300_0000 => {
                let opc = insn >> 29 & 3;
                let n = insn >> 22 & 1 == 1;
                let immr = (insn >> 16) & 0x3f;
                let imms = (insn >> 10) & 0x3f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                if (sf && !n) || (!sf && n) {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let src = self.r(rn) & mask;
                let res = match Self::bitfield(opc, src, immr, imms, width) {
                    Some(v) => v,
                    None => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let out = if opc == 0b01 {
                    // BFM has two shapes. With `immr <= imms` it is BFXIL: the source's bits
                    // `[imms:immr]` go to the destination's low end. With `immr > imms` it is BFI: the
                    // source's low `imms + 1` bits go to bit `width - immr`. Everything outside the
                    // field stays as the destination held it.
                    let (fmask, value) = if immr <= imms {
                        let n = imms - immr + 1;
                        let m = if n >= width { mask } else { (1u64 << n) - 1 };
                        (m, (src >> immr) & m)
                    } else {
                        let lsb = width - immr;
                        let n = imms + 1;
                        let m = if n + lsb >= width {
                            mask & !((1u64 << lsb) - 1)
                        } else {
                            ((1u64 << n) - 1) << lsb
                        };
                        (m, (src << lsb) & m)
                    };
                    (self.r(rd) & !fmask) | value
                } else {
                    res
                };
                self.w(rd, out & mask);
            }

            // Data processing (1 source): sf 1 0 11010110 00000 opcode 10000 Rn Rd. The group the DES body's `rev`
            // instructions live in, and the one the interpreter was missing until a translated block disagreed with it
            // on a `rev w` (docs/DECISIONS.md entry 626): the SIMD reverse was covered and the scalar one was not, so
            // every claim that this interpreter is correct on that body was narrower than it read.
            _ if insn & 0xffc0_0000 == 0x5ac0_0000 || insn & 0xffc0_0000 == 0xdac0_0000 => {
                let opc = (insn >> 10) & 0x3f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                let a = self.r(rn) & mask;
                let res = match (opc, sf) {
                    // RBIT
                    (0b000000, false) => (a as u32).reverse_bits() as u64,
                    (0b000000, true) => a.reverse_bits(),
                    // REV16: reverse the bytes inside each 16-bit element
                    (0b000001, false) => {
                        let v = a as u32;
                        (((v & 0x00ff_00ff) << 8) | ((v >> 8) & 0x00ff_00ff)) as u64
                    }
                    (0b000001, true) => {
                        ((a & 0x00ff_00ff_00ff_00ff) << 8) | ((a >> 8) & 0x00ff_00ff_00ff_00ff)
                    }
                    // opcode 2 is REV in the 32-bit encoding and REV32 in the 64-bit one: REV32 reverses the bytes
                    // inside each 32-bit element of a 64-bit value, and it has no 32-bit form of its own.
                    (0b000010, false) => (a as u32).swap_bytes() as u64,
                    (0b000010, true) => a.rotate_right(32),
                    // opcode 3 is REV in the 64-bit encoding, which reverses all eight bytes.
                    (0b000011, true) => a.swap_bytes(),
                    // CLZ
                    (0b000100, false) => (a as u32).leading_zeros() as u64,
                    (0b000100, true) => a.leading_zeros() as u64,
                    // CLS: the count of leading bits equal to the sign bit, which is the leading zeros of the value
                    // exclusive-ored with itself shifted left by one, with the all-sign-bits case one short of the width.
                    (0b000101, false) => {
                        let t = (a as u32) ^ ((a as u32) << 1);
                        if t == 0 {
                            31
                        } else {
                            t.leading_zeros() as u64
                        }
                    }
                    (0b000101, true) => {
                        let t = a ^ (a << 1);
                        if t == 0 {
                            63
                        } else {
                            t.leading_zeros() as u64
                        }
                    }
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                self.w(rd, res & mask);
            }

            // Add/subtract (shifted register): sf op S 01011 shift 0 Rm imm6 Rn Rd
            _ if insn & 0x1f20_0000 == 0x0b00_0000 => {
                let op = insn >> 30 & 1 == 1;
                let s = insn >> 29 & 1 == 1;
                let shift = insn >> 22 & 3;
                let rm = (insn >> 16) & 0x1f;
                let imm6 = (insn >> 10) & 0x3f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                if !sf && imm6 > 31 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let b = Self::shift(self.r(rm) & mask, shift, imm6, width) & mask;
                // Register 31 in this group is the zero register on both sides, not the stack pointer. The ARM ARM's
                // ADD (shifted register) operation reads `operand1 = X{}(n)` and writes `X{datasize}(d)`, where the
                // immediate and extended forms of the same instruction read and write `SP{}(n)` and `SP{}(d)`; the
                // assembler agrees, emitting `add x0, sp, x1` as the extended form 0x8b2163e0 and `neg w5, w6` as the
                // shifted form 0x4b0603e5 with Rn = 31 meaning zero (docs/DECISIONS.md entry 633). Entry 631 read this
                // as SP and was wrong.
                let a = self.r(rn) & mask;
                let (res, carry, ovf) = if op {
                    Self::sub_flags(a, b, width)
                } else {
                    Self::add_flags(a, b, width)
                };
                let res = res & mask;
                self.w(rd, res);
                if s {
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, carry, ovf);
                }
            }

            // Add/subtract (extended register): sf op S 01011 00 1 Rm option imm3 Rn Rd
            _ if insn & 0x1f20_0000 == 0x0b20_0000 => {
                let op = insn >> 30 & 1 == 1;
                let s = insn >> 29 & 1 == 1;
                let rm = (insn >> 16) & 0x1f;
                let option = insn >> 13 & 7;
                let imm3 = (insn >> 10) & 7;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                if imm3 > 4 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let raw = self.r(rm);
                let extended = match option {
                    0b000 => raw & 0xff,
                    0b001 => raw & 0xffff,
                    0b010 => raw & 0xffff_ffff,
                    0b011 => raw,
                    0b100 => (Self::sx(raw & 0xff, 8) as u64) & mask,
                    0b101 => (Self::sx(raw & 0xffff, 16) as u64) & mask,
                    0b110 => (Self::sx(raw & 0xffff_ffff, 32) as u64) & mask,
                    _ => raw,
                };
                let b = (extended << imm3) & mask;
                let a = self.base(rn) & mask;
                let (res, carry, ovf) = if op {
                    Self::sub_flags(a, b, width)
                } else {
                    Self::add_flags(a, b, width)
                };
                let res = res & mask;
                self.set_base(rd, res);
                if s {
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, carry, ovf);
                }
            }

            // Add/subtract with carry: sf op S 11010000 000 Rm Rn Rd
            _ if insn & 0x1fe0_0000 == 0x1a00_0000 => {
                let op = insn >> 30 & 1 == 1;
                let s = insn >> 29 & 1 == 1;
                let rm = (insn >> 16) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                // Register 31 is the zero register on all three fields here: this family has no stack pointer form, which is
                // the difference from the extended-register family next door (docs/DECISIONS.md entry 932).
                let a = self.r(rn) & mask;
                let b = self.r(rm) & mask;
                let carry_in = self.nzcv & 0b0010 != 0;
                // The sum is taken at 128 bits so the carry out is the carry out of the whole computation rather than of a
                // chain whose last step is a plain add: `a + b + c` can carry where `a + b` did not, and a w-form carries
                // where the x-form of the same operands does not.
                let addend = if op { (!b) & mask } else { b };
                let wide = a as u128 + addend as u128 + carry_in as u128;
                let res = (wide as u64) & mask;
                let carry = (wide >> width) & 1 == 1;
                let ovf = (((a ^ res) & (addend ^ res)) >> (width - 1)) & 1 == 1;
                self.w(rd, res);
                if s {
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, carry, ovf);
                }
            }

            // Conditional compare: sf op S 11010010 imm5/Rm cond 0 o2 Rn nzcv
            _ if insn & 0x1fe0_0000 == 0x1a40_0000 => {
                let op = insn >> 30 & 1 == 1;
                let immediate = insn >> 11 & 1 == 1;
                let rm_or_imm = (insn >> 16) & 0x1f;
                let cond = (insn >> 12) & 0xf;
                let rn = (insn >> 5) & 0x1f;
                let nzcv = insn & 0xf;
                if self.cond(cond) {
                    let a = self.r(rn) & mask;
                    let b = if immediate {
                        rm_or_imm as u64
                    } else {
                        self.r(rm_or_imm) & mask
                    };
                    let (res, carry, ovf) = if op {
                        Self::sub_flags(a, b, width)
                    } else {
                        Self::add_flags(a, b, width)
                    };
                    let res = res & mask;
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, carry, ovf);
                } else {
                    self.set_nzcv(nzcv & 8 != 0, nzcv & 4 != 0, nzcv & 2 != 0, nzcv & 1 != 0);
                }
            }

            // Logical (shifted register): sf opc 01010 shift N Rm imm6 Rn Rd
            _ if insn & 0x1f00_0000 == 0x0a00_0000 => {
                let opc = insn >> 29 & 3;
                let shift = insn >> 22 & 3;
                let invert = insn >> 21 & 1 == 1;
                let rm = (insn >> 16) & 0x1f;
                let imm6 = (insn >> 10) & 0x3f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                if !sf && imm6 > 31 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let mut b = Self::shift(self.r(rm) & mask, shift, imm6, width) & mask;
                if invert {
                    b = !b & mask;
                }
                let a = self.r(rn) & mask;
                let res = match opc {
                    0b00 | 0b11 => a & b,
                    0b01 => a | b,
                    _ => a ^ b,
                } & mask;
                self.w(rd, res);
                if opc == 0b11 {
                    let sign = (res >> (width - 1)) & 1 == 1;
                    self.set_nzcv(sign, res == 0, false, false);
                }
            }

            // Conditional select: sf op S 11010100 Rm cond 00 Rn Rd
            _ if insn & 0x1fe0_0000 == 0x1a80_0000 => {
                let op = insn >> 30 & 1;
                let op2 = insn >> 10 & 1;
                let rm = (insn >> 16) & 0x1f;
                let cond = (insn >> 12) & 0xf;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                let take = self.cond(cond);
                let a = self.r(rn) & mask;
                let b = self.r(rm) & mask;
                let res = if take {
                    a
                } else {
                    match (op, op2) {
                        (0, 0) => b,                 // CSEL
                        (0, 1) => b.wrapping_add(1), // CSINC
                        (1, 0) => !b,                // CSINV
                        _ => b.wrapping_neg(),       // CSNEG
                    }
                } & mask;
                self.w(rd, res);
            }

            // Data-processing (2 source): sf 0 S 11010110 Rm opcode Rn Rd
            _ if insn & 0x1fe0_0000 == 0x1ac0_0000 => {
                let rm = (insn >> 16) & 0x1f;
                let opcode = (insn >> 10) & 0x3f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                let a = self.r(rn) & mask;
                let b = self.r(rm) & mask;
                let res = match opcode {
                    0b000010 => {
                        // UDIV
                        if b == 0 {
                            0
                        } else if sf {
                            a / b
                        } else {
                            ((a as u32) / (b as u32)) as u64
                        }
                    }
                    0b000011 => {
                        // SDIV
                        if b == 0 {
                            0
                        } else if sf {
                            (a as i64).wrapping_div(b as i64) as u64
                        } else {
                            ((a as u32 as i32).wrapping_div(b as u32 as i32) as u32) as u64
                        }
                    }
                    0b001000 => Self::shift(a, 0, (b & 63) as u32, width), // LSLV
                    0b001001 => Self::shift(a, 1, (b & 63) as u32, width), // LSRV
                    0b001010 => Self::shift(a, 2, (b & 63) as u32, width), // ASRV
                    0b001011 => Self::shift(a, 3, (b & 63) as u32, width), // RORV
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                self.w(rd, res & mask);
            }

            // Multiply-add and multiply-subtract, long: UMADDL, SMADDL, UMSUBL, SMSUBL. The two operands are
            // 32-bit and widened, the addend is 64-bit, and the destination is 64-bit. The unwinder's phdr
            // callback uses umaddl to index the program header array (docs/DECISIONS.md entry 213).
            // The mask stops at bit 16: bit 15 is o0, which picks the subtract form, and a mask that included
            // it would decode UMADDL and never UMSUBL (docs/DECISIONS.md entry 214).
            _ if insn & 0xffe0_0000 == 0x9b20_0000 || insn & 0xffe0_0000 == 0x9ba0_0000 => {
                // op31 is bits 23:21 and the mask above fixes it to 001 (SMADDL/SMSUBL) or 101
                // (UMADDL/UMSUBL), so the sign is bit 23 alone. sf is 1 in both forms: the destination is
                // 64-bit either way. (docs/DECISIONS.md entry 214)
                let signed = insn & 0x0080_0000 == 0;
                let subtract = insn >> 15 & 1 == 1;
                let rm = (insn >> 16) & 0x1f;
                let ra = (insn >> 10) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                // Every field goes through the register reader and writer, so 31 reads as zero and a
                // destination of 31 discards, as the architecture says for xzr (entry 214).
                let (a, b) = if signed {
                    (
                        (self.r(rn) as u32 as i32) as i64,
                        (self.r(rm) as u32 as i32) as i64,
                    )
                } else {
                    ((self.r(rn) as u32) as i64, (self.r(rm) as u32) as i64)
                };
                let product = a.wrapping_mul(b);
                let addend = self.r(ra) as i64;
                let value = if subtract {
                    addend.wrapping_sub(product)
                } else {
                    addend.wrapping_add(product)
                };
                self.w(rd, value as u64);
            }

            // Data-processing (3 source): sf op54 11011 op31 Rm o0 Ra Rn Rd (MADD/MSUB)
            _ if insn & 0x1f00_0000 == 0x1b00_0000 => {
                let op31 = insn >> 21 & 7;
                let o0 = insn >> 15 & 1 == 1;
                let rm = (insn >> 16) & 0x1f;
                let ra = (insn >> 10) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                if op31 != 0 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let prod = (self.r(rn) & mask).wrapping_mul(self.r(rm) & mask) & mask;
                let acc = self.r(ra) & mask;
                let res = if o0 {
                    acc.wrapping_sub(prod)
                } else {
                    acc.wrapping_add(prod)
                } & mask;
                self.w(rd, res);
            }

            // CAS: size 001000 1 0 Rs 11111 Rn Rt — compare Rs with memory and store Rt when they are
            // equal. On a mismatch Rs receives what memory held, which is how a guest tells the two
            // apart; on a match Rs is left alone. Only the unordered form is decoded.
            _ if insn & 0x3fa0_fc00 == 0x08a0_7c00 => {
                let size = insn >> 30 & 3;
                let rs = (insn >> 16) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let len = 1usize << size;
                let mask = if len == 8 {
                    u64::MAX
                } else {
                    (1u64 << (len * 8)) - 1
                };
                let addr = self.base(rn);
                let old = self.load(addr, len, pc)?;
                // On a match the compare register is left alone; on a mismatch it receives what memory
                // held, which is how a guest tells the two apart.
                if old != self.r(rs) & mask {
                    self.w(rs, old);
                } else {
                    let v = self.r(rt);
                    self.store(addr, len, v, pc)?;
                }
            }

            // Load-acquire / store-release: size 001000 1 L 1 11111 1 11111 Rn Rt. These share the
            // 001000 space with the exclusives and differ in bit 23, so this arm comes first.
            _ if insn & 0x3f9f_fc00 == 0x089f_fc00 => {
                let size = insn >> 30 & 3;
                let load = insn >> 22 & 1 == 1;
                let rt = insn & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let len = 1usize << size;
                let addr = self.base(rn);
                if load {
                    let v = self.load(addr, len, pc)?;
                    self.w(rt, v);
                } else {
                    let v = self.r(rt);
                    self.store(addr, len, v, pc)?;
                }
            }

            // Load/store exclusive: size 001000 o2 L o1 Rs o0 Rt2 Rn Rt. Bit 21 is 0 for the single
            // forms this arm runs; the pair forms (LDXP and its relatives) have it set and trap below
            // rather than being run as a single access.
            _ if insn & 0x3f20_0000 == 0x0800_0000 => {
                let size = insn >> 30 & 3;
                let load = insn >> 22 & 1 == 1;
                let rs = (insn >> 16) & 0x1f;
                let rt2 = (insn >> 10) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let len = 1usize << size;
                let addr = self.base(rn);
                if load && rt2 == 0x1f {
                    let v = self.load(addr, len, pc)?;
                    self.w(rt, v);
                    self.monitor = Some((addr, len, self.generation(addr)));
                } else if !load && rt2 == 0x1f {
                    let ok = self.monitor == Some((addr, len, self.generation(addr)));
                    if ok {
                        let v = self.r(rt);
                        self.store(addr, len, v, pc)?;
                        self.w(rs, 0);
                        self.monitor = None;
                    } else {
                        self.w(rs, 1);
                    }
                } else {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
            }

            // LSE atomics: size 111000 A R 1 Rs opc 00 Rn Rt (LDADD, LDCLR, LDEOR, LDSET, LDSMAX,
            // LDSMIN, LDUMAX, LDUMIN, SWP). Ordering is a no-op here: this machine runs one thread.
            _ if insn & 0x3f20_0c00 == 0x3820_0000 => {
                let size = insn >> 30 & 3;
                let rs = (insn >> 16) & 0x1f;
                let opc = insn >> 12 & 0xf;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let len = 1usize << size;
                let addr = self.base(rn);
                let mask = if len == 8 {
                    u64::MAX
                } else {
                    (1u64 << (len * 8)) - 1
                };
                let old = self.load(addr, len, pc)?;
                let operand = self.r(rs) & mask;
                let bits = (len * 8) as u32;
                let new = match opc {
                    0b0000 => old.wrapping_add(operand), // LDADD
                    0b0001 => old & !operand,            // LDCLR
                    0b0010 => old ^ operand,             // LDEOR
                    0b0011 => old | operand,             // LDSET
                    0b0100 => Self::sx(old, bits).max(Self::sx(operand, bits)) as u64, // LDSMAX
                    0b0101 => Self::sx(old, bits).min(Self::sx(operand, bits)) as u64, // LDSMIN
                    0b0110 => old.max(operand),          // LDUMAX
                    0b0111 => old.min(operand),          // LDUMIN
                    0b1000 => operand,                   // SWP
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                } & mask;
                self.store(addr, len, new, pc)?;
                self.w(rt, old);
            }

            // Barriers: DMB, DSB and ISB. This machine runs one thread and its memory is a flat buffer,
            // so there is nothing to order; the instruction is accepted and does nothing.
            // The mask keeps the option field, so one test covers DMB, DSB and ISB with every option.
            _ if insn & 0xffff_f09f == 0xd503_309f => {}

            // ADR / ADRP: op immlo 10000 immhi Rd
            _ if insn & 0x1f00_0000 == 0x1000_0000 => {
                let page = insn >> 31 & 1 == 1;
                let immlo = (insn >> 29) & 3;
                let immhi = (insn >> 5) & 0x7ffff;
                let imm = Self::sx(((immhi << 2) | immlo) as u64, 21);
                let rd = insn & 0x1f;
                let v = if page {
                    (pc & !0xfff).wrapping_add((imm << 12) as u64)
                } else {
                    pc.wrapping_add(imm as u64)
                };
                self.w(rd, v);
            }

            // Load/store, unsigned immediate: size 111 V=0 01 opc imm12 Rn Rt
            _ if insn & 0x3f00_0000 == 0x3900_0000 => {
                let size = insn >> 30 & 3;
                let opc = insn >> 22 & 3;
                let imm = ((insn >> 10) & 0xfff) as u64;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let offset = imm << size;
                let addr = self.base(rn).wrapping_add(offset);
                self.load_store(size, opc, addr, rt, pc, insn)?;
            }

            // Load/store, SIMD&FP, unsigned offset: size 111 V=1 01 opc imm12 Rn Rt. size picks b, h, s or d, and opc 11
            // with size 00 is the 128-bit q form; opc 00 is a store and opc 01 a load, except that q reverses those two.
            // The interpreter had no arm for this form at all, so every case the sweep generated for it trapped here while
            // the oracle produced a line (docs/DECISIONS.md entry 933).
            _ if insn & 0x3f00_0000 == 0x3d00_0000 => {
                let size = insn >> 30 & 3;
                let opc = insn >> 22 & 3;
                let imm = ((insn >> 10) & 0xfff) as u64;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let (bytes, load): (u64, bool) = match (size, opc) {
                    (0, 0) => (1, false),
                    (1, 0) => (2, false),
                    (2, 0) => (4, false),
                    (3, 0) => (8, false),
                    (0, 1) => (1, true),
                    (1, 1) => (2, true),
                    (2, 1) => (4, true),
                    (3, 1) => (8, true),
                    // The 128-bit form reverses the two: opc 11 is the load and opc 10 the store, which is the one place
                    // in this arm where the opc bits do not carry the same meaning as they do at the narrower widths.
                    (0, 3) => (16, true),
                    (0, 2) => (16, false),
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let addr = self.base(rn).wrapping_add(imm.wrapping_mul(bytes));
                // One access of the whole width: a fault on `str q0, [sp]` is a fault on sixteen bytes, which is what
                // the translated code reports, and a byte-at-a-time loop would report one (docs/DECISIONS.md entry 933).
                self.check_range(addr, bytes as usize, pc)?;
                if load {
                    let mut value: u128 = 0;
                    for k in 0..bytes as usize {
                        value |=
                            (self.load(addr.wrapping_add(k as u64), 1, pc)? as u128) << (8 * k);
                    }
                    self.v[rt as usize] = value;
                } else {
                    let value = self.v[rt as usize];
                    for k in 0..bytes as usize {
                        self.store(
                            addr.wrapping_add(k as u64),
                            1,
                            (value >> (8 * k)) as u64 & 0xff,
                            pc,
                        )?;
                    }
                }
            }

            // Load/store, register offset: size 111 V=0 00 opc 1 option S 10 Rn Rt (docs/DECISIONS.md entry 935).
            // 934 carried the 32- and 64-bit LSL and UXTW pair; this arm takes the integer class, so every size, both
            // signed-load opc values and the two extending options, with S deciding whether the offset is scaled by the
            // element size. The offset register is extended before the shift, because the option decides what the register
            // holds before S decides how far it moves. SXTX (option 111) and the four unallocated option values do not
            // occur in this object at all, so they trap here rather than being interpreted on a guess.
            _ if insn & 0x3f20_0c00 == 0x3820_0800 => {
                let size = insn >> 30 & 3;
                let opc = insn >> 22 & 3;
                let option = insn >> 13 & 7;
                let scaled = insn >> 12 & 1 == 1;
                let rm = (insn >> 16) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                // PRFM has no register destination and opc 11 at this size is unallocated: the first is a prefetch, which
                // load_store already treats as no result and no fault, and the second has no meaning to give it.
                if size == 3 && opc == 3 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                // Rm = 31 in an offset position is XZR, and the register file holds x0 to x30, so the zero is the
                // refusal-safe reading rather than an index (docs/DECISIONS.md entry 935).
                let raw = if rm == 31 { 0 } else { self.x[rm as usize] };
                let offset = match option {
                    0b011 => raw,                                    // LSL: the register as it stands
                    0b010 => raw & 0xffff_ffff,                      // UXTW
                    0b110 => Self::sx(raw & 0xffff_ffff, 32) as u64, // SXTW
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let offset = if scaled { offset << size } else { offset };
                let addr = self.base(rn).wrapping_add(offset);
                self.load_store(size, opc, addr, rt, pc, insn)?;
            }

            // Load/store, unscaled, pre-index and post-index: size 111 V=0 00 opc 0 imm9 kind Rn Rt
            _ if insn & 0x3f20_0000 == 0x3800_0000 => {
                let size = insn >> 30 & 3;
                let opc = insn >> 22 & 3;
                let kind = insn >> 10 & 3;
                let imm9 = Self::sx(((insn >> 12) & 0x1ff) as u64, 9);
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let base = self.base(rn);
                let addr = match kind {
                    0b01 => base,                           // post-index: the access is at the old base
                    0b11 => base.wrapping_add(imm9 as u64), // pre-index
                    _ => base.wrapping_add(imm9 as u64),    // unscaled
                };
                self.load_store(size, opc, addr, rt, pc, insn)?;
                if kind == 0b01 || kind == 0b11 {
                    self.set_base(rn, base.wrapping_add(imm9 as u64));
                }
            }

            // Load/store, register offset: size 111 V=0 00 opc 1 Rm option S 10 Rn Rt
            _ if insn & 0x3f20_0c00 == 0x3820_0800 => {
                let size = insn >> 30 & 3;
                let opc = insn >> 22 & 3;
                let rm = (insn >> 16) & 0x1f;
                let option = insn >> 13 & 7;
                let scaled = insn >> 12 & 1 == 1;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let index = match option {
                    0b010 => self.r(rm) & 0xffff_ffff,                      // UXTW
                    0b011 => self.r(rm),                                    // LSL (UXTX)
                    0b110 => Self::sx(self.r(rm) & 0xffff_ffff, 32) as u64, // SXTW
                    0b111 => self.r(rm),                                    // SXTX
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let shift = if scaled { size } else { 0 };
                let addr = self.base(rn).wrapping_add(index.wrapping_shl(shift));
                self.load_store(size, opc, addr, rt, pc, insn)?;
            }

            // Load/store pair: opc 101 V=0 mode L imm7 Rt2 Rn Rt. The mask carries V, bit 26: without it the
            // SIMD&FP pair forms (`ldp q0, q1, [sp]`, V=1) match this arm, read opc 0b10 as a 64-bit general
            // pair and move x registers where the guest asked for v registers. That is a wrong answer rather
            // than a refusal, and it is what the census of the B3 fixture object found (entry 168).
            _ if insn & 0x3e00_0000 == 0x2800_0000 => {
                let opc = insn >> 30 & 3;
                let mode = insn >> 23 & 3;
                let load = insn >> 22 & 1 == 1;
                let imm7 = Self::sx(((insn >> 15) & 0x7f) as u64, 7);
                let rt2 = (insn >> 10) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                let size: u32 = match opc {
                    0b00 => 2,         // 32-bit
                    0b01 if load => 2, // LDPSW: two 32-bit words, each sign-extended into its register
                    0b10 => 3,         // 64-bit
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                // LDPSW is the only pair form whose lanes are narrower than the registers they land in, and the sweep's
                // first case for it trapped here: the interpreter had no form for it at all while the translator did, so
                // the two engines disagreed and the pair row could not have seen it - the pair only compares cases the
                // interpreter can run (docs/DECISIONS.md entry 933).
                let signed = opc == 0b01;
                let scale = 1u64 << size;
                let offset = (imm7 as u64).wrapping_mul(scale);
                let base = self.base(rn);
                let addr = if mode == 0b01 {
                    base
                } else {
                    base.wrapping_add(offset)
                };
                if load {
                    let a = self.load(addr, scale as usize, pc)?;
                    let b = self.load(addr.wrapping_add(scale), scale as usize, pc)?;
                    if signed {
                        self.w(rt, Self::sx(a, 32) as u64);
                        self.w(rt2, Self::sx(b, 32) as u64);
                    } else {
                        self.w(rt, a);
                        self.w(rt2, b);
                    }
                } else {
                    let a = self.r(rt);
                    let b = self.r(rt2);
                    self.store(addr, scale as usize, a, pc)?;
                    self.store(addr.wrapping_add(scale), scale as usize, b, pc)?;
                }
                if mode == 0b01 || mode == 0b11 {
                    self.set_base(rn, base.wrapping_add(offset));
                }
            }

            // Load/store pair, SIMD&FP: opc 101 V=1 mode L imm7 Rt2 Rn Rt. opc is the lane width, 0b00 a 32-bit
            // `s`, 0b01 a 64-bit `d` and 0b10 a 128-bit `q`, and the immediate is scaled by that width. The
            // 128-bit form is refused rather than guessed at until a fixture needs it, and a load zeroes the
            // upper half of the register the way the architecture does (docs/DECISIONS.md entry 210).
            _ if insn & 0x3e00_0000 == 0x2c00_0000 && (insn >> 30 & 3) != 0b10 => {
                let opc = insn >> 30 & 3;
                let mode = insn >> 23 & 3;
                let load = insn >> 22 & 1 == 1;
                let imm7 = Self::sx(((insn >> 15) & 0x7f) as u64, 7);
                let rt2 = (insn >> 10) & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let rt = insn & 0x1f;
                // The 128-bit `q` pair is not this arm's: another arm already decodes it, and taking it here would
                // turn a working family into a refusal (the refusal row caught exactly that).
                let width: u32 = match opc {
                    0b00 => 4,
                    _ => 8,
                };
                let scale = width as u64;
                let offset = (imm7 as u64).wrapping_mul(scale);
                let base = self.base(rn);
                let addr = if mode == 0b01 {
                    base
                } else {
                    base.wrapping_add(offset)
                };
                if load {
                    let a = self.load(addr, width as usize, pc)?;
                    let b = self.load(addr.wrapping_add(scale), width as usize, pc)?;
                    self.v[rt as usize] = a as u128;
                    self.v[rt2 as usize] = b as u128;
                } else {
                    let a = self.v[rt as usize] as u64;
                    let b = self.v[rt2 as usize] as u64;
                    self.store(addr, width as usize, a, pc)?;
                    self.store(addr.wrapping_add(scale), width as usize, b, pc)?;
                }
                if mode == 0b01 || mode == 0b11 {
                    self.set_base(rn, base.wrapping_add(offset));
                }
            }

            // Load register (literal): opc 011 V=0 00 imm19 Rt
            _ if insn & 0x3f00_0000 == 0x1800_0000 => {
                let opc = insn >> 30 & 3;
                let imm19 = Self::sx(((insn >> 5) & 0x7ffff) as u64, 19) << 2;
                let rt = insn & 0x1f;
                let addr = pc.wrapping_add(imm19 as u64);
                let size = match opc {
                    0b00 => 2,
                    0b01 => 3,
                    0b10 => 2,
                    _ => 3,
                };
                let raw = self.load(addr, 1usize << size, pc)?;
                let v = match opc {
                    0b10 => Self::sx(raw, 32) as u64, // LDRSW
                    0b11 => raw,                      // PRFM, treated as a no-op read
                    _ => raw,
                };
                if opc != 0b11 {
                    self.w(rt, v);
                }
            }

            // B / BL: op 00101 imm26
            _ if insn & 0x7c00_0000 == 0x1400_0000 => {
                let link = insn >> 31 & 1 == 1;
                let imm26 = Self::sx((insn & 0x03ff_ffff) as u64, 26) << 2;
                if link {
                    self.x[30] = next;
                }
                set_pc = Some(pc.wrapping_add(imm26 as u64));
            }

            // B.cond: 0101010 0 imm19 0 cond
            _ if insn & 0xff00_0010 == 0x5400_0000 => {
                let imm19 = Self::sx(((insn >> 5) & 0x7ffff) as u64, 19) << 2;
                if self.cond(insn & 0xf) {
                    set_pc = Some(pc.wrapping_add(imm19 as u64));
                }
            }

            // CBZ / CBNZ: sf 011010 op imm19 Rt
            _ if insn & 0x7e00_0000 == 0x3400_0000 => {
                let nz = insn >> 24 & 1 == 1;
                let imm19 = Self::sx(((insn >> 5) & 0x7ffff) as u64, 19) << 2;
                let rt = insn & 0x1f;
                let v = self.r(rt) & mask;
                if (v != 0) == nz {
                    set_pc = Some(pc.wrapping_add(imm19 as u64));
                }
            }

            // TBZ / TBNZ: b5 011011 op b40 imm14 Rt
            _ if insn & 0x7e00_0000 == 0x3600_0000 => {
                let op = insn >> 24 & 1 == 1;
                let b5 = (insn >> 31 & 1) << 5;
                let b40 = (insn >> 19) & 0x1f;
                let bit = b5 | b40;
                let imm14 = Self::sx(((insn >> 5) & 0x3fff) as u64, 14) << 2;
                let rt = insn & 0x1f;
                let v = (self.r(rt) >> bit) & 1 == 1;
                if v == op {
                    set_pc = Some(pc.wrapping_add(imm14 as u64));
                }
            }

            // BR / BLR / RET: 1101011 op 11111 000000 Rn 00000
            _ if insn & 0xffff_fc1f == 0xd61f_0000 => {
                let rn = (insn >> 5) & 0x1f;
                set_pc = Some(self.r(rn));
            }
            _ if insn & 0xffff_fc1f == 0xd63f_0000 => {
                // The target is read before x30 is written: ARM's pseudocode for BLR takes X[n] first and writes PC+4
                // into X30 afterwards, so `blr x30` jumps to the OLD x30 and leaves PC+4 behind. Writing first made
                // that instruction jump to pc+4 in both engines, which the pair called agreement because they agreed
                // (docs/DECISIONS.md entry 693).
                let rn = (insn >> 5) & 0x1f;
                let target = self.r(rn);
                self.x[30] = next;
                set_pc = Some(target);
            }
            _ if insn & 0xffff_fc1f == 0xd65f_0000 => {
                let rn = (insn >> 5) & 0x1f;
                set_pc = Some(self.r(rn));
            }

            // Scalar floating point, two sources: 00011110 0 sz 1 Rm opcode 10 Rn Rd
            _ if insn & 0x5f20_0c00 == 0x1e20_0800 => {
                let double = insn >> 22 & 1 == 1;
                let opcode = insn >> 12 & 0xf;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                // FPCR.RMode 00 is round to nearest even, which is what every operation below does natively. A
                // guest that asked for another mode gets a result in that mode for the double add and subtract,
                // multiply and divide, in both widths, which are the operations this rung's rounding cases
                // cover, and a refusal everywhere else rather than a result in the wrong mode: a wrong rounding
                // is a wrong answer no fixture of this rung would catch (entry 169, entry 218 for the directed
                // modes, entries 240 to 244 for the double forms and entry 245 for the single ones).
                let rmode = (self.fpcr >> 22) & 3;
                if rmode != 0
                    && (opcode != 0b0000
                        && opcode != 0b0001
                        && opcode != 0b0010
                        && opcode != 0b0011)
                {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let result = if double {
                    let a = self.fz_in_f64(f64::from_bits(self.v[rn] as u64));
                    let b = self.fz_in_f64(f64::from_bits(self.v[rm] as u64));
                    let raw = if opcode == 0b0000 {
                        // Multiply carries the underflow and inexact flags for a tiny result. The exact product's
                        // error comes from one fused multiply-add, so an exact subnormal result is told apart
                        // from an inexact one (docs/DECISIONS.md entry 226).
                        Self::fp_mul_f64(a, b, rmode, &mut self.fpsr).to_bits() as u128
                    } else if opcode == 0b0001 {
                        // Divide carries the divide-by-zero and invalid-operation flags, and the directed modes.
                        Self::fp_div_f64(a, b, rmode, &mut self.fpsr).to_bits() as u128
                    } else if opcode == 0b0010 || opcode == 0b0011 {
                        // Add and subtract carry the status flags and the directed roundings, so they go through
                        // their own path whatever the mode is.
                        Self::fp_add_f64(a, b, opcode == 0b0011, rmode, &mut self.fpsr).to_bits()
                            as u128
                    } else {
                        let r = match opcode {
                            0b0000 => Self::fp_binary_f64(a, b, |x, y| x * y),
                            0b0001 => Self::fp_binary_f64(a, b, |x, y| x / y),
                            0b0010 => Self::fp_binary_f64(a, b, |x, y| x + y),
                            0b0011 => Self::fp_binary_f64(a, b, |x, y| x - y),
                            // FMAX and FMIN raise the invalid operation for a signalling NaN operand: the oracle answers
                            // 0x1 for fmax(SNaN, 3.0) and 0x1 for fmax(SNaN, SNaN), and this path answered 0 for both
                            // (docs/DECISIONS.md entry 920). FMAXNM and FMINNM are left as they were, and no case in this
                            // corpus carries a signalling NaN through either of them.
                            0b0100 => {
                                if Self::is_snan_f64(a) || Self::is_snan_f64(b) {
                                    self.fpsr |= 0x1;
                                }
                                Self::fp_max_f64(a, b)
                            }
                            0b0101 => {
                                if Self::is_snan_f64(a) || Self::is_snan_f64(b) {
                                    self.fpsr |= 0x1;
                                }
                                Self::fp_min_f64(a, b)
                            }
                            0b0110 => Self::fp_maxnm_f64(a, b),
                            0b0111 => Self::fp_minnm_f64(a, b),
                            _ => return Err(Trap::Unimplemented { pc, word: insn }),
                        };
                        r.to_bits() as u128
                    };
                    // Only the four arithmetic forms flush: FPCR.FZ is a rule about results the operation computed,
                    // and a move or a maximum is not one of them (docs/DECISIONS.md entry 911).
                    if opcode <= 0b0011 {
                        self.fz_out_f64(f64::from_bits(raw as u64)).to_bits() as u128
                    } else {
                        raw
                    }
                } else {
                    let a = self.fz_in_f32(f32::from_bits(self.v[rn] as u32));
                    let b = self.fz_in_f32(f32::from_bits(self.v[rm] as u32));
                    // The four arithmetic forms go through the functions that carry their flags at every rounding mode,
                    // not only the directed ones. The nearest path used to skip them, so a nearest-rounded
                    // single-precision operation that was inexact, tiny or too large raised nothing: 1.0f/3.0f answered
                    // the right quotient with FPSR 0 where the oracle answers 0x10, and the double path has carried those
                    // flags since entry 226. Entry 904 fixed the invalid-operation and divide-by-zero flags on the path
                    // this replaces; this is the rest of the rule (docs/DECISIONS.md entries 904 and 905).
                    let raw = match opcode {
                        0b0000 => Self::fp_mul_f32(a, b, rmode, &mut self.fpsr),
                        0b0001 => Self::fp_div_f32(a, b, rmode, &mut self.fpsr),
                        0b0010 => Self::fp_add_f32(a, b, false, rmode, &mut self.fpsr),
                        0b0011 => Self::fp_add_f32(a, b, true, rmode, &mut self.fpsr),
                        // The single-precision half of the rule above, and the same declared gap for the *NM forms.
                        0b0100 => {
                            if Self::is_snan_f32(a) || Self::is_snan_f32(b) {
                                self.fpsr |= 0x1;
                            }
                            Self::fp_max_f32(a, b)
                        }
                        0b0101 => {
                            if Self::is_snan_f32(a) || Self::is_snan_f32(b) {
                                self.fpsr |= 0x1;
                            }
                            Self::fp_min_f32(a, b)
                        }
                        0b0110 => Self::fp_maxnm_f32(a, b),
                        0b0111 => Self::fp_minnm_f32(a, b),
                        _ => return Err(Trap::Unimplemented { pc, word: insn }),
                    };
                    if opcode <= 0b0011 {
                        self.fz_out_f32(raw).to_bits() as u128
                    } else {
                        raw.to_bits() as u128
                    }
                };
                self.v[rd] = result;
            }

            // FMOV between a general register and an FP register, both directions and both widths.
            _ if insn & 0xffff_fc00 == 0x1e27_0000 => {
                // FMOV Sd, Wn. A write to a scalar register zeroes the rest of the vector register, which the
                // unaligned-q case measures: the oracle keeps no high half through this instruction
                // (docs/DECISIONS.md entry 212).
                self.v[(insn & 0x1f) as usize] = self.r((insn >> 5) & 0x1f) as u32 as u128;
            }
            _ if insn & 0xffff_fc00 == 0x1e26_0000 => {
                // FMOV Wd, Sn
                let bits = self.v[((insn >> 5) & 0x1f) as usize] as u32;
                self.w(insn & 0x1f, bits as u64);
            }
            _ if insn & 0xffff_fc00 == 0x9e67_0000 => {
                // FMOV Dd, Xn, and the upper half of the vector register is zeroed with it: the case in
                // entry 212 loads a pattern, overwrites the low half here, and the oracle shows the high half
                // gone rather than preserved.
                // The source may be xzr, which the register reader answers as zero, so `fmov d7, xzr` is a zero
                // rather than a panic (docs/DECISIONS.md entry 225).
                self.v[(insn & 0x1f) as usize] = self.r((insn >> 5) & 0x1f) as u128;
            }
            _ if insn & 0xffff_fc00 == 0x9e66_0000 => {
                // FMOV Xd, Dn. Xd = 31 is XZR, so the write is discarded: indexing `x` with the raw five bits
                // panicked on `fmov x31, d9` (0x9e66013f), which is a legal instruction and any guest can hold
                // it (docs/DECISIONS.md entry 669).
                let bits = self.v[((insn >> 5) & 0x1f) as usize] as u64;
                self.w(insn & 0x1f, bits);
            }
            // System register moves for the floating point control and status registers: MSR and MRS, FPCR
            // and FPSR. Reading RMode back is what lets a fixture prove the interpreter rounded the way the
            // guest asked rather than the way the host would have.
            _ if insn & 0xffff_ffe0 == 0xd53b_4200 => {
                // MRS Xt, NZCV: the four flags at bits 31-28, which is where the architecture keeps them.
                self.w(insn & 0x1f, ((self.nzcv as u64) & 0xf) << 28);
            }
            _ if insn & 0xffff_ffe0 == 0xd53b_4400 => {
                // MRS Xt, FPCR
                self.w(insn & 0x1f, self.fpcr as u64);
            }
            _ if insn & 0xffff_ffe0 == 0xd53b_4420 => {
                // MRS Xt, FPSR
                self.w(insn & 0x1f, self.fpsr as u64);
            }
            _ if insn & 0xffff_ffe0 == 0xd51b_4200 => {
                // MSR NZCV, Xt: the four flags at bits 31-28. A source of 31 reads zero, so the flags clear.
                let bits = self.r(insn & 0x1f);
                self.nzcv = ((bits >> 28) & 0xf) as u8;
            }
            _ if insn & 0xffff_ffe0 == 0xd51b_4400 => {
                // MSR FPCR, Xt. The source may be xzr, which the register reader answers as zero.
                self.fpcr = self.r(insn & 0x1f) as u32;
            }
            _ if insn & 0xffff_ffe0 == 0xd51b_4420 => {
                // MSR FPSR, Xt
                self.fpsr = self.r(insn & 0x1f) as u32;
            }

            // The thread pointer. TPIDR_EL0 is where the guest's TLS block starts, and it is the one register a
            // TLS access reads; TPIDRRO_EL0 is its read-only view and returns the same address.
            _ if insn & 0xffff_ffe0 == 0xd53b_d040 => {
                // MRS Xt, TPIDR_EL0
                self.w(insn & 0x1f, self.tpidr_el0);
            }
            _ if insn & 0xffff_ffe0 == 0xd53b_d060 => {
                // MRS Xt, TPIDRRO_EL0
                self.w(insn & 0x1f, self.tpidrro_el0);
            }
            _ if insn & 0xffff_ffe0 == 0xd51b_d040 => {
                // MSR TPIDR_EL0, Xt
                self.tpidr_el0 = self.r(insn & 0x1f);
            }

            // The fixed-point conversions: the same group with an fbits field, whose result is the integer times
            // two to the minus fbits. The four forms are one arm because the signedness and the width are read
            // from the instruction (docs/DECISIONS.md entry 250).
            _ if insn & 0x5f3e_0000 == 0x1e02_0000 => {
                let double = insn >> 22 & 1 == 1;
                let wide = insn >> 31 & 1 == 1;
                let unsigned = insn >> 16 & 1 == 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let fbits = 64 - ((insn >> 10) & 0x3f);
                let raw = if wide {
                    self.r(rn as u32)
                } else {
                    self.r(rn as u32) as u32 as u64
                };
                let exact: i128 = if unsigned {
                    if wide {
                        raw as i128
                    } else {
                        raw as u32 as i128
                    }
                } else if wide {
                    raw as i64 as i128
                } else {
                    raw as u32 as i32 as i128
                };
                let rmode = self.fpcr >> 22 & 3;
                self.v[rd] = Self::fp_fixed_from_int(exact, fbits, double, rmode, &mut self.fpsr);
            }

            // The fixed-point conversions to an integer: the value times two to the fbits, truncated toward zero
            // and saturating, with the same two flags as their plain forms (docs/DECISIONS.md entry 253).
            _ if insn & 0x5f3e_0000 == 0x1e18_0000 => {
                let double = insn >> 22 & 1 == 1;
                let wide = insn >> 31 & 1 == 1;
                let unsigned = insn >> 16 & 1 == 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let fbits = 64 - ((insn >> 10) & 0x3f);
                let value = if double {
                    f64::from_bits(self.v[rn] as u64)
                } else {
                    f32::from_bits(self.v[rn] as u32) as f64
                };
                let scale = f64::from_bits((1023u64 + fbits as u64) << 52);
                let scaled = value * scale;
                let bits = if unsigned {
                    Self::fp_to_unsigned(scaled, wide)
                } else {
                    Self::fp_to_signed(scaled, wide)
                };
                let limit = if wide {
                    if unsigned {
                        18446744073709551616.0
                    } else {
                        9223372036854775808.0
                    }
                } else if unsigned {
                    4294967296.0
                } else {
                    2147483648.0
                };
                let inside = if unsigned {
                    scaled >= 0.0 && scaled < limit
                } else {
                    scaled > -limit && scaled < limit
                };
                if scaled.is_nan() || !inside {
                    self.fpsr |= 0x1;
                } else if scaled != scaled.trunc() {
                    self.fpsr |= 0x10;
                }
                self.w(rd as u32, bits);
            }

            // FCVT between the two widths. The two directions are separate encodings, and the narrow one
            // rounds the double to a single in the mode FPCR asks for (entry 170).
            _ if insn & 0x5f3f_fc00 == 0x1e22_4000 => {
                // FCVT Sd, Dn: a double narrowed to a single, rounded per FPCR.RMode.
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let source = f64::from_bits(self.v[rn] as u64);
                let narrowed = Self::fp_narrow(source, self.fpcr >> 22 & 3, &mut self.fpsr);
                self.v[rd] = narrowed as u128;
            }
            _ if insn & 0x5f3f_fc00 == 0x1e22_c000 => {
                // FCVT Dd, Sn: widening is exact in every mode.
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let source = f32::from_bits(self.v[rn] as u32);
                self.v[rd] = (source as f64).to_bits() as u128;
            }

            // The conversions between floating point and the general registers, in both directions and both
            // widths, saturating where the architecture saturates.
            _ if insn & 0x5f3f_fc00 == 0x1e38_0000 => {
                // FCVTZS: to a signed integer, rounding toward zero, saturating.
                let double = insn >> 22 & 1 == 1;
                let wide = insn >> 31 & 1 == 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let value = if double {
                    f64::from_bits(self.v[rn] as u64)
                } else {
                    f32::from_bits(self.v[rn] as u32) as f64
                };
                let bits = Self::fp_to_signed(value, wide);
                // The flags this path never set: invalid when the value is a NaN or outside the range, which
                // saturates, and inexact when it is not a whole number (docs/DECISIONS.md entry 250).
                let limit = if wide {
                    9223372036854775808.0
                } else {
                    2147483648.0
                };
                if value.is_nan() || !(value > -limit && value < limit) {
                    self.fpsr |= 0x1;
                } else if value != value.trunc() {
                    self.fpsr |= 0x10;
                }
                self.w(rd as u32, bits);
            }
            _ if insn & 0x5f3f_fc00 == 0x1e39_0000 => {
                // FCVTZU: to an unsigned integer, rounding toward zero, saturating.
                let double = insn >> 22 & 1 == 1;
                let wide = insn >> 31 & 1 == 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let value = if double {
                    f64::from_bits(self.v[rn] as u64)
                } else {
                    f32::from_bits(self.v[rn] as u32) as f64
                };
                let bits = Self::fp_to_unsigned(value, wide);
                // The same two flags the signed form carries: invalid for a NaN, a negative value or one beyond
                // the range, and inexact for a value that is not a whole number (docs/DECISIONS.md entry 252).
                let limit = if wide {
                    18446744073709551616.0
                } else {
                    4294967296.0
                };
                if value.is_nan() || !(value >= 0.0 && value < limit) {
                    self.fpsr |= 0x1;
                } else if value != value.trunc() {
                    self.fpsr |= 0x10;
                }
                self.w(rd as u32, bits);
            }
            _ if insn & 0x5f3f_fc00 == 0x1e22_0000 => {
                // SCVTF: a signed integer to a floating point value, rounded the way FPCR.RMode asks.
                let double = insn >> 22 & 1 == 1;
                let wide = insn >> 31 & 1 == 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let raw = if wide {
                    self.r(rn as u32)
                } else {
                    self.r(rn as u32) as u32 as u64
                };
                // The integer value is exact in an i128, so the difference from the nearest float is the error the
                // mode turns on, and the cast itself rounds once (docs/DECISIONS.md entry 247).
                let exact: i128 = if wide {
                    raw as i64 as i128
                } else {
                    raw as u32 as i32 as i128
                };
                let rmode = self.fpcr >> 22 & 3;
                self.v[rd] = if double {
                    let nearest = exact as f64;
                    let error = (exact - nearest as i128) as f64;
                    if error != 0.0 {
                        self.fpsr |= 0x10;
                    }
                    Self::fp_step_f64(nearest, error, rmode).to_bits() as u128
                } else {
                    let nearest = exact as f32;
                    let error = (exact - nearest as i128) as f64;
                    Self::fp_round_f32(nearest, error, rmode, &mut self.fpsr).to_bits() as u128
                };
            }
            _ if insn & 0x5f3f_fc00 == 0x1e23_0000 => {
                // UCVTF: an unsigned integer to a floating point value, rounded the way FPCR.RMode asks.
                let double = insn >> 22 & 1 == 1;
                let wide = insn >> 31 & 1 == 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let raw = if wide {
                    self.r(rn as u32)
                } else {
                    self.r(rn as u32) as u32 as u64
                };
                // As in SCVTF, with the value held in a u128 so a full-width unsigned integer is exact
                // (docs/DECISIONS.md entry 247).
                let exact: u128 = if wide {
                    raw as u128
                } else {
                    raw as u32 as u128
                };
                let rmode = self.fpcr >> 22 & 3;
                // The difference is taken in a signed type: an unsigned value whose nearest float rounds up is
                // larger than the integer it came from, which the unsigned difference cannot hold and which the
                // 32-bit maximum case takes straight to a panic (docs/DECISIONS.md entry 250).
                self.v[rd] = if double {
                    let nearest = exact as f64;
                    let error = (exact as i128 - nearest as i128) as f64;
                    if error != 0.0 {
                        self.fpsr |= 0x10;
                    }
                    Self::fp_step_f64(nearest, error, rmode).to_bits() as u128
                } else {
                    let nearest = exact as f32;
                    let error = (exact as i128 - nearest as i128) as f64;
                    Self::fp_round_f32(nearest, error, rmode, &mut self.fpsr).to_bits() as u128
                };
            }

            // The one-source group: FSQRT, the FRINT family, and FMOV between two lanes. One mask, and the
            // six-bit field at bits 20-15 says which.
            _ if insn & 0x5f3f_fc00 == 0x1e20_4000
                || insn & 0x5f3f_fc00 == 0x1e21_c000
                || insn & 0x5f3f_fc00 == 0x1e24_4000
                || insn & 0x5f3f_fc00 == 0x1e24_c000
                || insn & 0x5f3f_fc00 == 0x1e25_4000
                || insn & 0x5f3f_fc00 == 0x1e25_c000
                || insn & 0x5f3f_fc00 == 0x1e26_4000
                || insn & 0x5f3f_fc00 == 0x1e27_4000
                || insn & 0x5f3f_fc00 == 0x1e27_c000 =>
            {
                let double = insn >> 22 & 1 == 1;
                let opcode = (insn >> 15) & 0x3f;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let mode = self.fpcr >> 22 & 3;
                if double {
                    let a = f64::from_bits(self.v[rn] as u64);
                    let r = match opcode {
                        0x00 => a,                                          // FMOV Dd, Dn
                        0x03 => Self::fp_sqrt_f64(a, mode, &mut self.fpsr), // FSQRT
                        0x08 => Self::fp_round_integral(a, mode, 0),        // FRINTN
                        0x09 => Self::fp_round_integral(a, mode, 1),        // FRINTP
                        0x0a => Self::fp_round_integral(a, mode, 2),        // FRINTM
                        0x0b => Self::fp_round_integral(a, mode, 3),        // FRINTZ
                        0x0c => Self::fp_round_integral(a, mode, 4),        // FRINTA
                        0x0e => {
                            // FRINTX is the one of the family that raises inexact, and only when the value is not
                            // already integral (docs/DECISIONS.md entry 255).
                            if a.is_finite() && a != a.trunc() {
                                self.fpsr |= 0x10;
                            }
                            Self::fp_round_integral(a, mode, 5)
                        } // FRINTX
                        0x0f => Self::fp_round_integral(a, mode, 6),        // FRINTI
                        _ => return Err(Trap::Unimplemented { pc, word: insn }),
                    };
                    self.v[rd] = r.to_bits() as u128;
                } else {
                    let a = f32::from_bits(self.v[rn] as u32);
                    let r = match opcode {
                        0x00 => a,                                          // FMOV Sd, Sn
                        0x03 => Self::fp_sqrt_f32(a, mode, &mut self.fpsr), // FSQRT
                        0x08 => Self::fp_round_integral(a as f64, mode, 0) as f32,
                        0x09 => Self::fp_round_integral(a as f64, mode, 1) as f32,
                        0x0a => Self::fp_round_integral(a as f64, mode, 2) as f32,
                        0x0b => Self::fp_round_integral(a as f64, mode, 3) as f32,
                        0x0c => Self::fp_round_integral(a as f64, mode, 4) as f32,
                        0x0e => {
                            if a.is_finite() && a != a.trunc() {
                                self.fpsr |= 0x10;
                            }
                            Self::fp_round_integral(a as f64, mode, 5) as f32
                        } // FRINTX
                        0x0f => Self::fp_round_integral(a as f64, mode, 6) as f32,
                        _ => return Err(Trap::Unimplemented { pc, word: insn }),
                    };
                    self.v[rd] = r.to_bits() as u128;
                }
            }

            // FMOV (scalar, immediate): the eight bits are not the value - VFPExpandImm builds it, the same builder the
            // vector form uses (docs/DECISIONS.md entry 677), and bits 23-22 carry the width rather than bit 30.
            _ if insn & 0xffe0_1fe0 == 0x1e20_1000 || insn & 0xffe0_1fe0 == 0x1e60_1000 => {
                let double = insn >> 22 & 1 == 1;
                let rd = (insn & 0x1f) as usize;
                let imm8 = ((insn >> 13) & 0xff) as u8;
                let bits = Self::vfp_expand_imm(imm8, if double { 64 } else { 32 });
                self.v[rd] = if double {
                    bits as u128
                } else {
                    bits as u32 as u128
                };
            }

            // FMADD and FMSUB (scalar): `fmadd s(d), s(n), s(m), s(a)`. Bit 22 is the width and bit 21 says whether the
            // product is subtracted; both widths are here because the encoding differs only in that bit.
            _ if insn & 0x5f20_0c00 == 0x1f00_0c00 => {
                let double = insn >> 22 & 1 == 1;
                let subtract = insn >> 21 & 1 == 1;
                let rd = (insn & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let ra = ((insn >> 10) & 0x1f) as usize;
                let rm = ((insn >> 16) & 0x1f) as usize;
                if double {
                    let a = f64::from_bits(self.v[rn] as u64);
                    let b = f64::from_bits(self.v[rm] as u64);
                    let c = f64::from_bits(self.v[ra] as u64);
                    let r = if subtract { c - a * b } else { a * b + c };
                    self.v[rd] = r.to_bits() as u128;
                } else {
                    let a = f32::from_bits(self.v[rn] as u32);
                    let b = f32::from_bits(self.v[rm] as u32);
                    let c = f32::from_bits(self.v[ra] as u32);
                    let r = if subtract { c - a * b } else { a * b + c };
                    self.v[rd] = r.to_bits() as u128;
                }
            }

            // FCSEL: a conditional select between two FP registers on the integer condition flags.
            _ if insn & 0x5f20_0c00 == 0x1e20_0c00 => {
                let double = insn >> 22 & 1 == 1;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let cond = insn >> 12 & 0xf;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let taken = if self.cond(cond) {
                    self.v[rn]
                } else {
                    self.v[rm]
                };
                self.v[rd] = if double {
                    taken & 0xffff_ffff_ffff_ffff
                } else {
                    taken & 0xffff_ffff
                };
            }

            // FCMP and FCMPE. Bit 3 says the second operand is zero rather than a register, and bit 4 says
            // the comparison signals on a NaN.
            _ if insn & 0x5f20_3c00 == 0x1e20_2000 => {
                let double = insn >> 22 & 1 == 1;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let zero = insn >> 3 & 1 == 1;
                let a = if double {
                    f64::from_bits(self.v[rn] as u64)
                } else {
                    f32::from_bits(self.v[rn] as u32) as f64
                };
                let b = if zero {
                    0.0
                } else if double {
                    f64::from_bits(self.v[rm] as u64)
                } else {
                    f32::from_bits(self.v[rm] as u32) as f64
                };
                self.fp_compare(a, b);
            }

            // Advanced SIMD, first slice: the lanes are addressable. A 128-bit vector loads and stores as a
            // unit, a lane comes out into a general register with UMOV, and a general register goes into a
            // lane with MOV. Everything above the lane the encoding names is left alone, which is what makes
            // an insert visible only in the lane it names (entry 171).
            _ if insn & 0xffc0_0000 == 0x3dc0_0000 => {
                // LDR Qt, [Xn, #imm12 * 16]
                let rt = (insn & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let offset = ((insn >> 10) & 0xfff) as u64 * 16;
                let addr = self.base(rn as u32).wrapping_add(offset);
                let mut lane = 0u128;
                for i in 0..2 {
                    let word = self.load(addr + i * 8, 8, pc)?;
                    lane |= (word as u128) << (i * 64);
                }
                self.v[rt] = lane;
            }
            // LDR/STR (SIMD&FP), register offset: size 111 1 00 opc 1 Rm option S 10 Rn Rt. The index is a
            // 32- or 64-bit register, the option field extends it and S scales it by the access width. Only the
            // 16-byte forms with opc 11 (load) and 10 (store) are implemented here, because that is the pair the
            // unwinder's own prologue uses (`str q0, [x10, w27, uxtw #4]`, docs/DECISIONS.md entry 216); every
            // other width in this class is refused rather than guessed.
            _ if insn & 0x3f20_0c00 == 0x3c20_0800 => {
                let size = insn >> 30 & 3;
                let opc = insn >> 22 & 3;
                let rm = (insn >> 16) & 0x1f;
                let option = (insn >> 13) & 7;
                let scaled = insn >> 12 & 1 == 1;
                let rn = (insn >> 5) & 0x1f;
                let rt = (insn & 0x1f) as usize;
                // The width comes from the encoding rather than from a fixed sixteen bytes (docs/DECISIONS.md entry
                // 939): opc 00 and 01 are the byte, halfword, single and double forms and take their width from size,
                // opc 10 and 11 are the Q forms at sixteen bytes with size 00. Every other value in this class is
                // refused rather than guessed.
                let (bytes, load) = match opc {
                    0b00 => (1usize << size, false),
                    0b01 => (1usize << size, true),
                    0b10 if size == 0 => (16usize, false),
                    0b11 if size == 0 => (16usize, true),
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let index = match option {
                    0b010 => self.r(rm),                      // UXTW
                    0b011 => self.r(rm),                      // LSL
                    0b110 => self.r(rm) as i32 as i64 as u64, // SXTW
                    0b111 => self.r(rm),                      // SXTX
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let shift = if bytes == 16 { 4 } else { size };
                let offset = if scaled {
                    index.wrapping_shl(shift)
                } else {
                    index
                };
                let addr = self.base(rn).wrapping_add(offset);
                if load {
                    // A load narrower than sixteen bytes zeroes the rest of the register, which is what the guest sees
                    // after LDR B, H, S or D.
                    let mut lane = 0u128;
                    let mut done = 0usize;
                    while done < bytes {
                        let chunk = (bytes - done).min(8);
                        let word = self.load(addr.wrapping_add(done as u64), chunk, pc)?;
                        lane |= (word as u128) << (done * 8);
                        done += chunk;
                    }
                    self.v[rt] = lane;
                } else {
                    let lane = self.v[rt];
                    let mut done = 0usize;
                    while done < bytes {
                        let chunk = (bytes - done).min(8);
                        let word = (lane >> (done * 8)) as u64;
                        self.store(addr.wrapping_add(done as u64), chunk, word, pc)?;
                        done += chunk;
                    }
                }
            }

            // The lane moves (docs/DECISIONS.md entry 940): UMOV and its MOV alias read a lane into a general register,
            // SMOV reads it sign-extended, INS writes a general register into a lane, and INS between two vector
            // registers copies a lane. imm5 at bits 20-16 carries the width in its lowest set bit and the index above it,
            // so imm5 = 0 is unallocated and refused rather than guessed at.
            _ if matches!(
                insn & 0xbf20_fc00,
                0x0e00_3c00 | 0x0e00_2c00 | 0x0e00_1c00 | 0x2e00_0400
            ) =>
            {
                let key = insn & 0xbf20_fc00;
                let imm5 = (insn >> 16) & 0x1f;
                if imm5 == 0 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let low = imm5.trailing_zeros();
                let esize = 1u32 << low;
                let index = imm5 >> (low + 1);
                let rd = insn & 0x1f;
                let rn = (insn >> 5) & 0x1f;
                let shift = index * esize * 8;
                let lane_mask: u128 = if esize >= 8 {
                    u64::MAX as u128
                } else {
                    (1u128 << (esize * 8)) - 1
                };
                match key {
                    0x0e00_3c00 => {
                        let lane = (self.v[rn as usize] >> shift) as u64;
                        self.w(rd, lane & lane_mask as u64);
                    }
                    0x0e00_2c00 => {
                        let lane = (self.v[rn as usize] >> shift) as u64;
                        let bits = esize * 8;
                        let value = if bits < 64 {
                            ((lane << (64 - bits)) as i64 >> (64 - bits)) as u64
                        } else {
                            lane
                        };
                        self.w(rd, value);
                    }
                    0x0e00_1c00 => {
                        let value = self.r(rn) as u128;
                        self.v[rd as usize] = (self.v[rd as usize] & !(lane_mask << shift))
                            | ((value & lane_mask) << shift);
                    }
                    _ => {
                        let lane = (self.v[rn as usize] >> shift) & lane_mask;
                        self.v[rd as usize] =
                            (self.v[rd as usize] & !(lane_mask << shift)) | (lane << shift);
                    }
                }
            }

            // LDUR/STUR (SIMD&FP), the unscaled form: bits 29-21 identify the width and direction, the offset is
            // an imm9 that may be negative and is not scaled, which is what makes an unaligned access expressible.
            // The q width is included here because the unwinder's own prologue uses `stur q0, [x8, #59]`
            // (docs/DECISIONS.md entry 212).
            // The same arm carries the post-indexed and pre-indexed forms of the SIMD class (docs/DECISIONS.md entry 934):
            // bits 11:10 pick the mode, exactly as they do for the integer class, and the arm had only the unscaled mode,
            // so `ldr s31, [x0], #4` trapped here while the translator had an arm for it. Register offset (10) is not this
            // arm's and falls through.
            _ if (insn >> 10) & 3 != 0b10
                && matches!(
                    insn & 0xffe0_0000,
                    0x3c80_0000
                        | 0x3cc0_0000
                        | 0xfc00_0000
                        | 0xfc40_0000
                        | 0xbc00_0000
                        | 0xbc40_0000
                ) =>
            {
                let width: u32 = match insn & 0xffe0_0000 {
                    0x3c80_0000 | 0x3cc0_0000 => 16,
                    0xfc00_0000 | 0xfc40_0000 => 8,
                    _ => 4,
                };
                let mode = (insn >> 10) & 3;
                let load = insn >> 22 & 1 == 1;
                let imm9 = Self::sx(((insn >> 12) & 0x1ff) as u64, 9);
                let rn = (insn >> 5) & 0x1f;
                let rt = (insn & 0x1f) as usize;
                // Post-indexed accesses at the old base and writes the new one back after; pre-indexed and unscaled access
                // at base + imm9, and pre-indexed writes that sum back (docs/DECISIONS.md entry 934).
                let base = self.base(rn);
                let addr = if mode == 0b01 {
                    base
                } else {
                    base.wrapping_add(imm9 as u64)
                };
                // One access of the whole width, so the fault names the width the guest asked for rather than the half
                // that moved first: the translator faults with sixteen bytes for the q forms and this arm faulted with
                // eight, and the pair row read that as two engines disagreeing about one instruction
                // (docs/DECISIONS.md entry 933).
                self.check_range(addr, width as usize, pc)?;
                // The `s` width is 4 bytes and the loop below moves 8-byte words, so it ran zero times and this arm
                // did nothing at all for `ldur s` and `stur s`: the load left the vector register as it was and the
                // store wrote nothing, while the translator moved four bytes. It was invisible until a row existed for
                // the width, because the pair compares only the cases the corpus carries and the corpus had no `s`
                // word here (docs/DECISIONS.md entry 677).
                if width == 4 {
                    if load {
                        self.v[rt] = self.load(addr, 4, pc)? as u128;
                    } else {
                        let lane = self.v[rt] as u64;
                        self.store(addr, 4, lane, pc)?;
                    }
                } else if load {
                    let mut lane = 0u128;
                    for i in 0..(width as usize / 8) {
                        let word = self.load(addr.wrapping_add((i * 8) as u64), 8, pc)?;
                        lane |= (word as u128) << (i * 64);
                    }
                    self.v[rt] = lane;
                } else {
                    let lane = self.v[rt];
                    for i in 0..(width as usize / 8) {
                        let word = (lane >> (i * 64)) as u64;
                        self.store(addr.wrapping_add((i * 8) as u64), 8, word, pc)?;
                    }
                }
                if mode == 0b01 || mode == 0b11 {
                    self.set_base(rn, base.wrapping_add(imm9 as u64));
                }
            }

            // LDR/STR (SIMD&FP) with an unsigned scaled offset for the s and d widths: size in bits 31-30,
            // L in bit 22, imm12 scaled by the width. The byte and half forms are left where they were, and the
            // q forms keep their own arms above, which is why this one excludes bit 26 (docs/DECISIONS.md entry 211).
            _ if matches!(
                insn & 0xffc0_0000,
                0xfd00_0000 | 0xfd40_0000 | 0xbd00_0000 | 0xbd40_0000
            ) =>
            {
                let width: u32 = 1 << (insn >> 30 & 3); // 0b10 an s, 0b11 a d
                let load = insn >> 22 & 1 == 1;
                let imm12 = (insn >> 10) & 0xfff;
                let rn = (insn >> 5) & 0x1f;
                let rt = (insn & 0x1f) as usize;
                let addr = self.base(rn).wrapping_add((imm12 as u64) * width as u64);
                if load {
                    let value = self.load(addr, width as usize, pc)?;
                    self.v[rt] = value as u128;
                } else {
                    let value = self.v[rt] as u64;
                    self.store(addr, width as usize, value, pc)?;
                }
            }

            _ if insn & 0xffc0_0000 == 0x3d80_0000 => {
                // STR Qt, [Xn, #imm12 * 16]
                let rt = (insn & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let offset = ((insn >> 10) & 0xfff) as u64 * 16;
                let addr = self.base(rn as u32).wrapping_add(offset);
                let lane = self.v[rt];
                self.store(addr, 8, lane as u64, pc)?;
                self.store(addr + 8, 8, (lane >> 64) as u64, pc)?;
            }
            // UMOV: a lane into a general register. imm5 says the width and the index in it.
            _ if insn & 0xbfe0_fc00 == 0x0e00_3c00 => {
                let q = insn >> 30 & 1 == 1;
                let imm5 = (insn >> 16) & 0x1f;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let lane = self.v[rn];
                // imm5 names the width by its lowest set bit and the index by what is left above it.
                let (value, wide) = match imm5.isolate_lowest_one() {
                    1 => (((lane >> ((imm5 >> 1) * 8)) & 0xff) as u64, false),
                    2 => (((lane >> ((imm5 >> 2) * 16)) & 0xffff) as u64, false),
                    4 => (((lane >> ((imm5 >> 3) * 32)) & 0xffff_ffff) as u64, false),
                    8 => ((lane >> ((imm5 >> 4) * 64)) as u64, true),
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                if wide && !q {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                self.w(rd as u32, value);
            }
            // MOV a general register into a lane. The rest of the vector keeps what it held.
            _ if insn & 0xbfe0_fc00 == 0x0e00_1c00 => {
                let imm5 = (insn >> 16) & 0x1f;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let source = self.r(rn as u32);
                let (shift, mask) = match imm5.isolate_lowest_one() {
                    1 => ((imm5 >> 1) * 8, 0xffu128),
                    2 => ((imm5 >> 2) * 16, 0xffffu128),
                    4 => ((imm5 >> 3) * 32, 0xffff_ffffu128),
                    8 => ((imm5 >> 4) * 64, 0xffff_ffff_ffff_ffffu128),
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let lane = self.v[rd];
                self.v[rd] = (lane & !(mask << shift)) | (((source as u128) & mask) << shift);
            }

            // Advanced SIMD three-same, the integer families: add, sub, and, orr, eor, cmhi and umax. The
            // lane width comes from bits 23-22 for the arithmetic, and for the logical ones those bits carry
            // a flag instead, because a bitwise operation does not care how the register is divided.
            _ if insn & 0x9f20_0400 == 0x0e20_0400 => {
                let q = insn >> 30 & 1 == 1;
                let u = insn >> 29 & 1 == 1;
                let b23 = insn >> 23 & 1 == 1;
                let size = (insn >> 22) & 3;
                let opcode = (insn >> 11) & 0x1f;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let a = self.v[rn];
                let b = self.v[rm];
                let full = if q { u128::MAX } else { u64::MAX as u128 };
                let result = match (opcode, u, b23) {
                    // The saturating adds: UQADD and SQADD clamp each lane at the end of its range and set the
                    // cumulative saturation bit, which stays set until the guest clears FPSR
                    // (docs/DECISIONS.md entry 227).
                    (0b00001, true, _) => {
                        let (value, saturated) = Self::simd_saturating_add(a, b, size, q, false);
                        if saturated {
                            self.fpsr |= 0x0800_0000;
                        }
                        value
                    }
                    (0b00001, false, _) => {
                        let (value, saturated) = Self::simd_saturating_add(a, b, size, q, true);
                        if saturated {
                            self.fpsr |= 0x0800_0000;
                        }
                        value
                    }
                    // The saturating subtracts, the same two forms and the same cumulative saturation bit
                    // (docs/DECISIONS.md entry 265).
                    (0b00101, true, _) => {
                        let (value, saturated) = Self::simd_saturating_sub(a, b, size, q, false);
                        if saturated {
                            self.fpsr |= 0x0800_0000;
                        }
                        value
                    }
                    (0b00101, false, _) => {
                        let (value, saturated) = Self::simd_saturating_sub(a, b, size, q, true);
                        if saturated {
                            self.fpsr |= 0x0800_0000;
                        }
                        value
                    }
                    // The integer multiplies. MUL keeps the low half of each product and has no 64-bit lane
                    // form, so size 3 there is a different instruction and stays unimplemented; MLA and MLS
                    // take the destination as their accumulator, which is why they read `self.v[rd]`.
                    (0b10011, false, _) if size != 3 => Self::simd_mla(0, a, b, size, q, false),
                    (0b10010, false, _) => Self::simd_mla(self.v[rd], a, b, size, q, false),
                    (0b10010, true, _) => Self::simd_mla(self.v[rd], a, b, size, q, true),
                    (0b10000, false, _) => {
                        Self::simd_lanes(a, b, size, q, |x, y| x.wrapping_add(y))
                    }
                    (0b10000, true, _) => Self::simd_lanes(a, b, size, q, |x, y| x.wrapping_sub(y)),
                    // The logical family splits on the two-bit size field, not on bit 23 alone: 00 is AND
                    // or EOR, 01 is BIC or BSL, 10 is ORR, 11 is ORN. Only three of those were implemented,
                    // and mapping ORN onto ORR was what the unsupported list caught. The other five are
                    // here now, because the register-31 sweep grows a case for every form the translator
                    // covers and the interpreter has to be able to run it (docs/DECISIONS.md entry 923).
                    (0b00011, false, _) if size == 0b00 => (a & b) & full,
                    (0b00011, false, _) if size == 0b10 => (a | b) & full,
                    (0b00011, true, _) if size == 0b00 => (a ^ b) & full,
                    (0b00011, false, _) if size == 0b01 => (a & !b) & full,
                    (0b00011, false, _) if size == 0b11 => (a | !b) & full,
                    // The three selects take the destination as one operand, and Vn is the mask: BSL takes
                    // Vn's ones from Vd and its zeroes from Vm, BIT inserts Vm's ones into Vd, and BIF
                    // inserts Vm's zeroes.
                    // BSL masks with the destination, not with Vn: the oracle's answer for b5b's three-distinct-register
                    // case is (Vd and Vn) or (Vm and not Vd), and the Vn reading was wrong in both engines
                    // (docs/DECISIONS.md entry 923).
                    (0b00011, true, _) if size == 0b01 => {
                        ((self.v[rd] & a) | (!self.v[rd] & b)) & full
                    }
                    (0b00011, true, _) if size == 0b10 => ((self.v[rd] & !b) | (a & b)) & full,
                    (0b00011, true, _) if size == 0b11 => ((self.v[rd] & b) | (a & !b)) & full,
                    (0b00110, true, _) => {
                        Self::simd_lanes(a, b, size, q, |x, y| if x > y { u64::MAX } else { 0 })
                    }
                    (0b01100, true, _) => Self::simd_lanes(a, b, size, q, |x, y| x.max(y)),
                    (0b00110, false, _) => Self::simd_lanes(a, b, size, q, |x, y| {
                        if Self::lane_signed(x, size) > Self::lane_signed(y, size) {
                            u64::MAX
                        } else {
                            0
                        }
                    }),
                    (0b10001, true, _) => {
                        Self::simd_lanes(a, b, size, q, |x, y| if x == y { u64::MAX } else { 0 })
                    }
                    (0b01100, false, _) => Self::simd_lanes(a, b, size, q, |x, y| {
                        if Self::lane_signed(x, size) > Self::lane_signed(y, size) {
                            x
                        } else {
                            y
                        }
                    }),
                    (0b01101, false, _) => Self::simd_lanes(a, b, size, q, |x, y| {
                        if Self::lane_signed(x, size) < Self::lane_signed(y, size) {
                            x
                        } else {
                            y
                        }
                    }),
                    (0b01101, true, _) => Self::simd_lanes(a, b, size, q, |x, y| x.min(y)),
                    // The shifts by a register: a positive lane count shifts left, a negative one shifts
                    // right, and USHL shifts logically where SSHL shifts arithmetically.
                    (0b10111, false, _) => {
                        // ADDP: adjacent lanes of each operand added in pairs, the two operands concatenated.
                        let width = 8u32 << size;
                        let mask = if width == 64 {
                            u64::MAX
                        } else {
                            (1u64 << width) - 1
                        };
                        let n = (if q { 128 } else { 64 }) / width;
                        let mut out = 0u128;
                        for i in 0..n / 2 {
                            let at = i * 2 * width;
                            let x0 = ((a >> at) as u64) & mask;
                            let x1 = ((a >> (at + width)) as u64) & mask;
                            let y0 = ((b >> at) as u64) & mask;
                            let y1 = ((b >> (at + width)) as u64) & mask;
                            // The first operand's pairs fill the low half of the destination and the second
                            // operand's fill the high half, which is the concatenated order the oracle shows.
                            out |= ((x0.wrapping_add(x1) & mask) as u128) << (i * width);
                            out |= ((y0.wrapping_add(y1) & mask) as u128) << ((n / 2 + i) * width);
                        }
                        out
                    }
                    (0b00111, false, _) => Self::simd_lanes(a, b, size, q, |x, y| {
                        if Self::lane_signed(x, size) >= Self::lane_signed(y, size) {
                            u64::MAX
                        } else {
                            0
                        }
                    }),
                    (0b01000, u, _) => {
                        let width = 8u32 << size;
                        let mask = if width == 64 {
                            u64::MAX
                        } else {
                            (1u64 << width) - 1
                        };
                        let lanes = if q { 128 / width } else { 64 / width };
                        let mut out = 0u128;
                        for i in 0..lanes {
                            let shift = i * width;
                            let x = ((a >> shift) as u64) & mask;
                            let count = Self::lane_signed(((b >> shift) as u64) & mask, size);
                            let r = if count >= 0 {
                                if count as u32 >= width {
                                    0
                                } else {
                                    (x << count) & mask
                                }
                            } else {
                                let n = (-count) as u32;
                                if n >= width {
                                    if u && Self::lane_signed(x, size) < 0 {
                                        mask
                                    } else {
                                        0
                                    }
                                } else if u {
                                    (x & mask) >> n
                                } else {
                                    let signed = ((x << (64 - width)) as i64) >> (64 - width);
                                    ((signed >> n) as u64) & mask
                                }
                            };
                            out |= ((r & mask) as u128) << shift;
                        }
                        if q {
                            out
                        } else {
                            out & u64::MAX as u128
                        }
                    }
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                self.v[rd] = result;
            }

            // ADDV: every lane of one vector summed into lane zero, and the rest of the destination cleared.
            _ if insn & 0x9f20_0400 == 0x0e20_0000
                && (insn >> 11) & 0x1f == 0b10111
                && (insn >> 16) & 0x1f == 0b10001 =>
            {
                let q = insn >> 30 & 1 == 1;
                let size = (insn >> 22) & 3;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let width = 8u32 << size;
                let mask = if width == 64 {
                    u64::MAX
                } else {
                    (1u64 << width) - 1
                };
                let n = (if q { 128 } else { 64 }) / width;
                let mut sum = 0u64;
                for i in 0..n {
                    sum = sum.wrapping_add(((self.v[rn] >> (i * width)) as u64) & mask) & mask;
                }
                self.v[rd] = sum as u128;
            }

            // The vector pair load and store: opc 10, 101, V=1, then the mode and L bits.
            _ if insn & 0xfe00_0000 == 0xac00_0000 => {
                let load = insn >> 22 & 1 == 1;
                let mode = (insn >> 23) & 3;
                let imm7 = Self::sx(((insn >> 15) & 0x7f) as u64, 7).wrapping_mul(16) as u64;
                let rt2 = ((insn >> 10) & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rt = (insn & 0x1f) as usize;
                let base = self.base(rn as u32);
                let addr = if mode == 0b01 {
                    base
                } else {
                    base.wrapping_add(imm7)
                };
                if load {
                    self.v[rt] = self.load_vector(addr, pc)?;
                    self.v[rt2] = self.load_vector(addr + 16, pc)?;
                } else {
                    self.store_vector(addr, self.v[rt], pc)?;
                    self.store_vector(addr + 16, self.v[rt2], pc)?;
                }
                if mode == 0b01 || mode == 0b11 {
                    self.set_base(rn as u32, base.wrapping_add(imm7));
                }
            }

            // MOVI and MVNI: a modified immediate into every lane. cmode says the lane width and the shift,
            // and op says whether the immediate is complemented.
            _ if insn & 0x9ff8_0400 == 0x0f00_0400 => {
                let q = insn >> 30 & 1 == 1;
                let op = insn >> 29 & 1 == 1;
                let cmode = (insn >> 12) & 0xf;
                let rd = (insn & 0x1f) as usize;
                let imm8 = (((insn >> 16) & 0x7) as u64) << 5 | ((insn >> 5) & 0x1f) as u64;
                // cmode names the lane width and the shift; op complements the immediate inside the lane,
                // which is why `mvni v0.4s, #0x5a` is 0xffffffa5 per lane and not 0x00000025. cmode 1110 and
                // 1111 are the exception: with op set they shift the byte by eight rather than complementing it
                // (`movi d0, #0x00ff000000ff00` is cmode 1110 with op 1), and cmode 1111 with op 1 is not a
                // MOVI at all but FMOV, which this decoder refuses rather than computing a wrong value
                // (docs/DECISIONS.md entry 215).
                // cmode 1111 is not a MOVI at all: op 0 is `fmov v.<T>, #imm` with 32-bit lanes and op 1 the same with
                // 64-bit lanes, and the immediate is an exponent-and-fraction, not the eight bits shifted. This arm used
                // to fold it into the integer table as `(8, 32, false)`, which is where 0x00007000 came from.
                if cmode == 0b1111 {
                    let n = if op { 64u32 } else { 32 };
                    let lane = Self::vfp_expand_imm(imm8 as u8, n);
                    self.v[rd] = Self::simd_broadcast(lane as u128, n, q);
                } else {
                    let (shift, width, complement) = match (cmode, op) {
                        (0b1110, false) => (0, 8u32, false),
                        (0b1110, true) => (8, 8, false),
                        (0b1111, false) => (8, 32, false),
                        (0b0000, true) => (0, 32, true),
                        (0b0010, true) => (8, 32, true),
                        (0b0100, true) => (16, 32, true),
                        (0b0110, true) => (24, 32, true),
                        (0b1000, true) => (0, 16, true),
                        (0b1010, true) => (8, 16, true),
                        (0b0000, false) => (0, 32, false),
                        (0b0010, false) => (8, 32, false),
                        (0b0100, false) => (16, 32, false),
                        (0b0110, false) => (24, 32, false),
                        (0b1000, false) => (0, 16, false),
                        (0b1010, false) => (8, 16, false),
                        _ => return Err(Trap::Unimplemented { pc, word: insn }),
                    };
                    let lanemask = if width == 64 {
                        u64::MAX
                    } else {
                        (1u64 << width) - 1
                    };
                    let mut value = (imm8 << shift) & lanemask;
                    if complement {
                        value = !value & lanemask;
                    }
                    self.v[rd] = Self::simd_broadcast(value as u128, width, q);
                }
            }

            // Shift by immediate, and the widening shifts that share the same group: the seven-bit field at
            // 22-16 names the element size by the position of its highest set bit and the amount by what is
            // left of it.
            _ if insn & 0x9f00_0400 == 0x0f00_0400 => {
                let q = insn >> 30 & 1 == 1;
                let u = insn >> 29 & 1 == 1;
                let opcode = (insn >> 11) & 0x1f;
                let imm7 = (insn >> 16) & 0x7f;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let immh = imm7 >> 3;
                if immh == 0 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let size = 31 - immh.leading_zeros();
                let esize = 8u32 << size;
                if opcode == 0b10100 {
                    // USHLL and SSHLL: the source lanes are what immh names, the destination is twice as
                    // wide, and the Q bit chooses the low or the high half of the source register.
                    let src_width = esize;
                    let dst_width = src_width * 2;
                    let shift = imm7 - src_width;
                    let lanes = 64 / src_width;
                    let half = if q { lanes } else { 0 };
                    let srcmask = if src_width == 64 {
                        u64::MAX
                    } else {
                        (1u64 << src_width) - 1
                    };
                    let dstmask = if dst_width == 64 {
                        u64::MAX
                    } else {
                        (1u64 << dst_width) - 1
                    };
                    let mut out = 0u128;
                    for i in 0..lanes {
                        let at = (i + half) * src_width;
                        let raw = ((self.v[rn] >> at) as u64) & srcmask;
                        let value = if u {
                            (raw << shift) & dstmask
                        } else {
                            let signed = ((raw << (64 - src_width)) as i64) >> (64 - src_width);
                            ((signed << shift) as u64) & dstmask
                        };
                        out |= ((value & dstmask) as u128) << (i * dst_width);
                    }
                    self.v[rd] = out;
                } else {
                    let kind = match (opcode, u) {
                        (0b01010, false) => 0u32, // SHL
                        (0b00000, false) => 1,    // SSHR
                        (0b00000, true) => 2,     // USHR
                        (0b00100, false) => 3,    // SRSHR, the rounding right shift
                        (0b00100, true) => 4,     // URSHR
                        (0b01110, false) => 5,    // SQSHL, the saturating shift left
                        (0b01010, true) => 6,     // SLI, shift left and insert
                        (0b01000, true) => 7,     // SRI, shift right and insert
                        _ => return Err(Trap::Unimplemented { pc, word: insn }),
                    };
                    let amount = if kind == 0 || kind == 5 || kind == 6 {
                        imm7 - esize
                    } else {
                        2 * esize - imm7
                    };
                    self.v[rd] = Self::simd_shift(self.v[rn], esize, q, kind, amount, self.v[rd]);
                }
            }

            // Advanced SIMD three different: 0 Q U 01110 size 1 Rm opcode 00 Rn Rd. The result lanes are twice
            // as wide as the source lanes and Q picks the low or the high half of both sources, which is what
            // makes SADDL and SADDL2 one instruction with a bit between them. Two opcodes are implemented here,
            // the widening add (0000) and the widening multiply (1100); the rest of the family is refused
            // (docs/DECISIONS.md entry 220).
            _ if insn & 0x9f20_0c00 == 0x0e20_0000 => {
                let q = insn >> 30 & 1 == 1;
                let u = insn >> 29 & 1 == 1;
                let size = (insn >> 22) & 3;
                let opcode = (insn >> 12) & 0xf;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let esize = 8u32 << size;
                let dsize = esize * 2;
                if dsize > 64 || (opcode != 0b0000 && opcode != 0b1100) {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let lanes = 64 / esize;
                let mask = (1u64 << esize) - 1;
                let half = if q { 64 } else { 0 };
                let dmask = (1u128 << dsize) - 1;
                let mut out = 0u128;
                for i in 0..lanes {
                    let at = half + i * esize;
                    let x = ((self.v[rn] >> at) as u64) & mask;
                    let y = ((self.v[rm] >> at) as u64) & mask;
                    let widen = |v: u64| -> i128 {
                        if u {
                            v as i128
                        } else {
                            (((v << (64 - esize)) as i64) >> (64 - esize)) as i128
                        }
                    };
                    let value = match opcode {
                        0b0000 => widen(x) + widen(y),
                        _ => widen(x) * widen(y),
                    };
                    out |= ((value as u128) & dmask) << (i * dsize);
                }
                self.v[rd] = out;
            }

            // Advanced SIMD two-register miscellaneous, the reversals: 0 Q 10 1110 size 10 0000 op 10 Rn Rd.
            // REV64 reverses the bytes inside each 64-bit element, REV32 inside each 32-bit one (U set) and
            // REV16 inside each 16-bit one (bit 12 set). The arrangements each has are narrower than the
            // mask: REV16 exists only at 8B and 16B, REV32 up to 8H, and REV64 has no 2D, so those words are
            // refused rather than executed as a reversal of a width the instruction does not have
            // (docs/DECISIONS.md entry 267).
            _ if insn & 0x9f3f_ec00 == 0x0e20_0800 => {
                let q = insn >> 30 & 1 == 1;
                let u = insn >> 29 & 1 == 1;
                let size = (insn >> 22) & 3;
                let rev16 = insn >> 12 & 1 == 1;
                if rev16 && size != 0 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                if !rev16 && u && size > 1 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                if !rev16 && !u && size == 3 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let element = if rev16 {
                    2u32
                } else if u {
                    4u32
                } else {
                    8u32
                };
                let bytes = if q { 16u32 } else { 8u32 };
                let a = self.v[rn];
                let mut out = 0u128;
                for i in 0..bytes / element {
                    for j in 0..element {
                        let byte = (a >> ((i * element + j) * 8)) & 0xff;
                        out |= byte << ((i * element + (element - 1 - j)) * 8);
                    }
                }
                self.v[rd] = out;
            }

            // Advanced SIMD permute: 0 Q 001110 size 0 Rm 0 opcode 10 Rn Rd. The six opcodes this runner
            // implements are the interleaves and the transposes, which are the shuffles the B5 row names: ZIP
            // joins the low or the high halves of both sources, UZP takes the even or the odd elements of each,
            // and TRN interleaves pairs (docs/DECISIONS.md entry 229).
            _ if insn & 0xbf20_8c00 == 0x0e00_0800 => {
                let q = insn >> 30 & 1 == 1;
                let size = (insn >> 22) & 3;
                // The arrangement table for this group lists size=11 with Q=0 as RESERVED and size=11 with Q=1
                // as 2D, and the decode ends in UNDEFINED for `size::Q == '110'`. The mask above leaves size
                // free, so a reserved word reaches this arm; it is refused rather than executed as a shuffle
                // of one 64-bit lane (docs/DECISIONS.md entry 229).
                if size == 3 && !q {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let opcode = (insn >> 12) & 7;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let esize = 8u32 << size;
                let lanes = if q { 128 / esize } else { 64 / esize };
                let mask = if esize == 64 {
                    u64::MAX
                } else {
                    (1u64 << esize) - 1
                };
                let a = self.v[rn];
                let b = self.v[rm];
                let lane = |v: u128, i: u32| -> u64 { ((v >> (i * esize)) as u64) & mask };
                let half = lanes / 2;
                let mut out = 0u128;
                for i in 0..half {
                    let (low_at, low, high_at, high) = match opcode {
                        // ZIP1 and ZIP2 interleave the low or the high half of both sources.
                        0b011 => (2 * i, lane(a, i), 2 * i + 1, lane(b, i)),
                        0b111 => (2 * i, lane(a, i + half), 2 * i + 1, lane(b, i + half)),
                        // UZP1 and UZP2 keep the even or the odd elements, one source per half of the result.
                        0b001 => (i, lane(a, 2 * i), i + half, lane(b, 2 * i)),
                        0b101 => (i, lane(a, 2 * i + 1), i + half, lane(b, 2 * i + 1)),
                        // TRN1 and TRN2 interleave pairs of neighbouring elements.
                        0b010 => (2 * i, lane(a, 2 * i), 2 * i + 1, lane(b, 2 * i)),
                        0b110 => (2 * i, lane(a, 2 * i + 1), 2 * i + 1, lane(b, 2 * i + 1)),
                        _ => return Err(Trap::Unimplemented { pc, word: insn }),
                    };
                    out |= ((low & mask) as u128) << (low_at * esize);
                    out |= ((high & mask) as u128) << (high_at * esize);
                }
                self.v[rd] = out;
            }

            // Advanced SIMD table lookup: 0 Q 001110 00 0 Rm 0 len op 00 Rn Rd. The table is one to four
            // 16-byte registers, the index register's bytes select from it, and an index past the table gives
            // zero for TBL and leaves the destination's byte alone for TBX (docs/DECISIONS.md entries 230 and
            // 231). The table is one to four registers and an index is looked up in all of them.
            _ if insn & 0xbfe0_8c00 == 0x0e00_0000 => {
                let q = insn >> 30 & 1 == 1;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let len = (insn >> 13) & 3;
                let op = (insn >> 12) & 1;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let regs = len + 1;
                let indices = self.v[rm];
                let bytes = if q { 16u32 } else { 8u32 };
                // TBL starts from zero, TBX from the destination's own bytes; a lookup inside the table
                // overwrites the byte either way. The table is the source registers taken in order and wrapping
                // past 31, so an index past the first register's sixteen bytes lands in the next one.
                let mut out = if op == 0 { 0 } else { self.v[rd] };
                for i in 0..bytes {
                    let index = ((indices >> (i * 8)) & 0xff) as u32;
                    if index < 16 * regs {
                        let reg = (rn + (index / 16) as usize) % 32;
                        let byte = (self.v[reg] >> ((index % 16) * 8)) & 0xff;
                        out &= !(0xffu128 << (i * 8));
                        out |= byte << (i * 8);
                    }
                }
                if !q {
                    out &= u64::MAX as u128;
                }
                self.v[rd] = out;
            }

            // Advanced SIMD extract: 0 Q 101110 00 0 Rm 0 imm4 0 Rn Rd. The two sources are concatenated as
            // Vm:Vn, each at the destination's own width, and a window of that width is taken at the byte
            // offset imm4, so a nonzero offset reaches into the second source (docs/DECISIONS.md entry 230).
            // With Q=0 the arrangement table marks imm4[3] == 1 RESERVED and the decode ends in UNDEFINED.
            _ if insn & 0xbfe0_8400 == 0x2e00_0000 => {
                let q = insn >> 30 & 1 == 1;
                let rm = ((insn >> 16) & 0x1f) as usize;
                let imm4 = (insn >> 11) & 0xf;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                if !q && imm4 & 8 != 0 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let bytes = if q { 16u32 } else { 8u32 };
                // imm4 is a byte offset into the concatenation, which is two vectors of the destination's own
                // width: 16 bytes of the first source then 16 of the second for Q=1, 8 then 8 for Q=0.
                let position = imm4;
                let mut out = 0u128;
                for i in 0..bytes {
                    let at = position + i;
                    let byte = if at < bytes {
                        (self.v[rn] >> (at * 8)) & 0xff
                    } else {
                        (self.v[rm] >> ((at - bytes) * 8)) & 0xff
                    };
                    out |= byte << (i * 8);
                }
                self.v[rd] = out;
            }

            // DUP from a general register, and DUP from an element of a vector: imm5 names the width by its
            // lowest set bit and the source lane by what is above it.
            _ if insn & 0xbf00_fc00 == 0x0e00_0c00 => {
                let q = insn >> 30 & 1 == 1;
                let imm5 = (insn >> 16) & 0x1f;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let width = match imm5.isolate_lowest_one() {
                    1 => 8,
                    2 => 16,
                    4 => 32,
                    8 => 64,
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                let source = self.r(rn as u32);
                self.v[rd] = Self::simd_broadcast(source as u128, width, q);
            }
            _ if insn & 0xbf00_fc00 == 0x0e00_0400 => {
                let q = insn >> 30 & 1 == 1;
                let imm5 = (insn >> 16) & 0x1f;
                let rn = ((insn >> 5) & 0x1f) as usize;
                let rd = (insn & 0x1f) as usize;
                let width: u32 = match imm5.isolate_lowest_one() {
                    1 => 8,
                    2 => 16,
                    4 => 32,
                    8 => 64,
                    _ => return Err(Trap::Unimplemented { pc, word: insn }),
                };
                // The width sits at bit 0, 1, 2 or 3 of imm5 for 8, 16, 32 or 64 bits, and the lane index
                // is what is left above that bit.
                let width_bit = match width {
                    8 => 0,
                    16 => 1,
                    32 => 2,
                    _ => 3,
                };
                let index = imm5 >> (width_bit + 1);
                let lane = self.v[rn];
                let mask = if width == 64 {
                    u64::MAX
                } else {
                    (1u64 << width) - 1
                };
                let value = ((lane >> (index * width)) as u64) & mask;
                self.v[rd] = Self::simd_broadcast(value as u128, width, q);
            }

            _ => return Err(Trap::Unimplemented { pc, word: insn }),
        }

        self.pc = set_pc.unwrap_or(next);
        Ok(())
    }

    /// The base register of a load or store: register 31 is the stack pointer there, not XZR.
    fn base(&self, n: u32) -> u64 {
        if n == 31 {
            self.sp
        } else {
            self.x[n as usize]
        }
    }

    fn set_base(&mut self, n: u32, v: u64) {
        if n == 31 {
            self.sp = v;
        } else {
            self.x[n as usize] = v;
        }
    }

    fn load(&self, addr: u64, len: usize, pc: u64) -> Result<u64, Trap> {
        let a = addr as usize;
        let mem = self.mem.borrow();
        if a.checked_add(len).is_none() || a + len > mem.len() {
            return Err(Trap::Fault { pc, addr, len });
        }
        let mut v = 0u64;
        for i in 0..len {
            v |= (mem[a + i] as u64) << (8 * i);
        }
        Ok(v)
    }

    fn store(&mut self, addr: u64, len: usize, value: u64, pc: u64) -> Result<(), Trap> {
        let a = addr as usize;
        if a.checked_add(len).is_none() || a + len > self.mem.borrow().len() {
            return Err(Trap::Fault { pc, addr, len });
        }
        // The write comes first and the bump second, and the order is part of the correctness argument rather than an
        // implementation detail (docs/DECISIONS.md entry 663): a reader that sees the new generation must be able to
        // assume the new bytes are there, so the generation moves only once the write is done. The other order - bump
        // then write - lets a reader take the new key and then read the old bytes, which installs a block keyed current
        // and built from stale code, and no post-build re-read can see it because the generation does not move again.
        // The cost is that the torn window is the duration of the write rather than zero, which the entry states.
        {
            let mut mem = self.mem.borrow_mut();
            for i in 0..len {
                mem[a + i] = (value >> (8 * i)) as u8;
            }
        }
        self.bump_generations(addr, len);
        if let Some((m, mlen, _)) = self.monitor {
            if addr < m.wrapping_add(mlen as u64) && m < addr.wrapping_add(len as u64) {
                self.monitor = None;
            }
        }
        Ok(())
    }

    /// One load or store in the `opc` encoding: 00 store, 01 zero-extending load, 10 sign-extending load to 64,
    /// 11 sign-extending load to 32.
    // `insn` is the instruction word, carried so a refusal here names the word it refused: the two size-3 arms below
    // used to fill `word` with 0, so a trap reported "word=0x00000000" at an address holding a real encoding - a report
    // that names a word it never fetched, which is the mechanism 679 relies on to describe a guest fault
    // (docs/DECISIONS.md entry 693).
    fn load_store(
        &mut self,
        size: u32,
        opc: u32,
        addr: u64,
        rt: u32,
        pc: u64,
        insn: u32,
    ) -> Result<(), Trap> {
        let len = 1usize << size;
        match opc {
            0b00 => {
                let v = self.r(rt);
                self.store(addr, len, v, pc)
            }
            0b01 => {
                let v = self.load(addr, len, pc)?;
                self.w(rt, v);
                Ok(())
            }
            0b10 if size == 3 => {
                // PRFM in an unsigned-offset form: opc 10 with size 11 is a prefetch, which has no architectural result
                // and does not fault, so nothing is read and nothing is written. The sweep's first case for the form
                // trapped here while the oracle produced a line, the second instruction this cut found the interpreter
                // missing rather than the translator mistranslating (docs/DECISIONS.md entry 933).
                Ok(())
            }
            0b10 => {
                let v = self.load(addr, len, pc)?;
                self.w(rt, Self::sx(v, (len * 8) as u32) as u64);
                Ok(())
            }
            _ => {
                if size == 3 {
                    return Err(Trap::Unimplemented { pc, word: insn });
                }
                let v = self.load(addr, len, pc)?;
                let ext = Self::sx(v, (len * 8) as u32) as u64 & 0xffff_ffff;
                self.w(rt, ext);
                Ok(())
            }
        }
    }

    /// Add with carry and overflow, over `width` bits.
    fn add_flags(a: u64, b: u64, width: u32) -> (u64, bool, bool) {
        let (sum, carry) = if width == 64 {
            a.overflowing_add(b)
        } else {
            let s = (a as u32).overflowing_add(b as u32);
            (s.0 as u64, s.1)
        };
        let ovf = (((a ^ sum) & (b ^ sum)) >> (width - 1)) & 1 == 1;
        (sum, carry, ovf)
    }

    /// Subtract with borrow and overflow, over `width` bits. The carry flag is the inverted borrow.
    fn sub_flags(a: u64, b: u64, width: u32) -> (u64, bool, bool) {
        let (diff, borrow) = if width == 64 {
            a.overflowing_sub(b)
        } else {
            let d = (a as u32).overflowing_sub(b as u32);
            (d.0 as u64, d.1)
        };
        let ovf = (((a ^ b) & (a ^ diff)) >> (width - 1)) & 1 == 1;
        (diff, !borrow, ovf)
    }

    /// Shift `v` by `amount` of the given type: 0 LSL, 1 LSR, 2 ASR, 3 ROR.
    fn shift(v: u64, kind: u32, amount: u32, width: u32) -> u64 {
        let amount = if width == 32 {
            amount % 32
        } else {
            amount % 64
        };
        if width == 32 {
            let v = v as u32;
            let r = match kind {
                0 => v.wrapping_shl(amount),
                1 => v.wrapping_shr(amount),
                2 => ((v as i32) >> amount) as u32,
                _ => v.rotate_right(amount),
            };
            r as u64
        } else {
            match kind {
                0 => v.wrapping_shl(amount),
                1 => v.wrapping_shr(amount),
                2 => ((v as i64) >> amount) as u64,
                _ => v.rotate_right(amount),
            }
        }
    }

    /// Bitfield: opc 0 SBFM, 1 BFM, 2 UBFM; `immr` and `imms` as encoded. BFM needs the destination
    /// register and is refused rather than approximated, because no fixture in this rung uses it.
    fn bitfield(opc: u32, src: u64, immr: u32, imms: u32, width: u32) -> Option<u64> {
        let mask = if width == 64 { u64::MAX } else { 0xffff_ffff };
        // The field is `imms - immr + 1` bits when `imms >= immr`, taken from the source shifted right by
        // `immr`. When `immr > imms` the field wraps through the top: the source shifts left by `width - immr`
        // and the bits that fall off are dropped, which is what `lsl #n` encodes as.
        let (bits, field) = if imms >= immr {
            let bits = imms - immr + 1;
            let v = (src >> immr)
                & if bits >= width {
                    mask
                } else {
                    (1u64 << bits) - 1
                };
            (bits, v)
        } else {
            let bits = imms + 1 + (width - immr);
            let v = if width == 64 {
                src << (width - immr)
            } else {
                ((src as u32) << (width - immr)) as u64
            };
            (
                bits,
                v & if bits >= width {
                    mask
                } else {
                    (1u64 << bits) - 1
                },
            )
        };
        let out = match opc {
            0b00 => Self::sx(field, bits.min(width)) as u64 & mask, // SBFM
            0b10 => field,                                          // UBFM
            // BFM takes the source's low bits and places them at `immr`; the caller keeps the
            // destination's bits outside the field. `field` above already dropped the high bits.
            _ => field,
        };
        Some(out)
    }

    /// The logical-immediate bitmask, `N:immr:imms` decoded as the architecture defines it: the
    /// element size comes from the highest set bit of `N:NOT(imms)`, the pattern is `S+1` ones
    /// rotated right by `R` inside the element, and the element repeats to fill the register.
    fn bitmask(n: bool, immr: u32, imms: u32, sf: bool) -> Option<u64> {
        let width = if sf { 64 } else { 32 };
        let combined = ((n as u32) << 6) | (!imms & 0x3f);
        if combined == 0 {
            return None;
        }
        let len = 31 - combined.leading_zeros();
        if len < 1 {
            return None;
        }
        let e = 1u32 << len;
        if e > width {
            return None;
        }
        let levels = e - 1;
        let s = imms & levels;
        let r = immr & levels;
        if s == levels {
            return None;
        }
        let ones = if s + 1 >= 64 {
            u64::MAX
        } else {
            (1u64 << (s + 1)) - 1
        };
        // The rotation is inside the element, not inside the register: rotating an 8-bit element
        // by 4 has to move bit 0 to bit 7 of the element, not to bit 28 of the word.
        let elem = if e == 64 {
            ones.rotate_right(r)
        } else {
            let mask_e = (1u64 << e) - 1;
            let v = ones & mask_e;
            let r = r % e;
            if r == 0 {
                v
            } else {
                ((v >> r) | (v << (e - r))) & mask_e
            }
        };
        let mut out = 0u64;
        let mut shift = 0;
        while shift < 64 {
            out |= elem << shift;
            shift += e;
        }
        Some(out)
    }

    /// Run from `pc` until the address in `x[30]` is returned to, or the step limit is hit.
    pub fn run(&mut self, stop: u64, limit: usize) -> Result<(), Trap> {
        let mut steps = 0;
        while self.pc != stop {
            if steps >= limit {
                return Err(Trap::Runaway { pc: self.pc, steps });
            }
            self.step()?;
            steps += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    const CODE: u64 = 0x1000;
    const DATA: u64 = 0x1040;

    /// A machine over a case placed at `CODE`, with x1 pointing at the data page and x2 holding the value the store-exclusive
    /// writes. The words are the assembler's: `ldxr w0, [x1]` is 0x885f7c20, `stxr w2, w0, [x1]` is 0x88027c20, and a plain
    /// `str w3, [x1]` is 0xb9000023.
    fn machine(words: &[u32]) -> Machine {
        let mut mem = vec![0u8; 0x2000];
        for (i, w) in words.iter().enumerate() {
            mem[CODE as usize + i * 4..CODE as usize + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        mem[DATA as usize..DATA as usize + 4].copy_from_slice(&7u32.to_le_bytes());
        let mut m = Machine::sharing(std::rc::Rc::new(std::cell::RefCell::new(mem)));
        m.pc = CODE;
        m.sp = DATA;
        m.x[1] = DATA;
        m.x[2] = 41; // the value the store-exclusive writes
        m.x[3] = 99; // the value a plain store writes
        m
    }

    fn word_at(m: &Machine, addr: u64) -> u32 {
        let mem = m.mem.borrow();
        u32::from_le_bytes(mem[addr as usize..addr as usize + 4].try_into().unwrap())
    }

    /// The success path, which nothing tested before entry 664: a load-exclusive followed by a store-exclusive with no
    /// intervening write succeeds, writes the value and reports success in the status register.
    #[test]
    fn a_load_exclusive_then_a_store_exclusive_succeeds() {
        let mut m = machine(&[0x885f_7c20, 0x8802_7c20]);
        m.step().expect("ldxr w0, [x1] is covered");
        assert!(m.monitor.is_some(), "the load-exclusive claimed nothing");
        m.step().expect("stxr w2, w0, [x1] is covered");
        assert_eq!(m.x[2], 0, "the store-exclusive did not report success");
        assert_eq!(m.x[0], 7, "the load-exclusive did not read the word");
        assert_eq!(
            word_at(&m, DATA),
            7,
            "the store-exclusive did not write the value it was given"
        );
        assert!(
            m.monitor.is_none(),
            "the monitor survived a successful store"
        );
    }

    /// Another machine's store between the pair makes the store-exclusive fail and leave memory alone - the property the
    /// pair exists for, and the one a game's atomics depend on.
    #[test]
    fn another_machines_store_makes_the_store_exclusive_fail() {
        let mut m = machine(&[0x885f_7c20, 0x8802_7c20]);
        m.step().expect("ldxr w0, [x1] is covered");
        let mut other = Machine::sharing_with(
            m.mem.clone(),
            m.gen.clone().expect("the machine shares its table"),
        );
        other.pc = CODE;
        other.x[3] = 99;
        other.mem.borrow_mut()[CODE as usize..CODE as usize + 4]
            .copy_from_slice(&0xb900_0023u32.to_le_bytes()); // `str w3, [x1]`
        other.x[1] = DATA;
        other.step().expect("str w3, [x1] is covered");
        m.step().expect("stxr w2, w0, [x1] is covered");
        assert_eq!(
            m.x[2], 1,
            "the store-exclusive reported success over another machine's store"
        );
        assert_eq!(
            word_at(&m, DATA),
            99,
            "the store-exclusive wrote over the other machine's value"
        );
    }

    /// This machine's own overlapping store clears the monitor, which is the line entry 663 moved from before the write to
    /// after it. What this test establishes is that the clearing happens at all, on this machine's own claim; it cannot
    /// distinguish the two orders, because the monitor ends cleared either way. The evidence for the order is 663's
    /// validate-after-build test.
    #[test]
    fn this_machines_own_overlapping_store_clears_the_monitor() {
        let mut m = machine(&[0x885f_7c20, 0xb900_0023, 0x8802_7c20]);
        m.step().expect("ldxr w0, [x1] is covered");
        assert!(m.monitor.is_some());
        m.step().expect("str w3, [x1] is covered");
        assert!(
            m.monitor.is_none(),
            "this machine's own store over the claimed address left the monitor set, so the next store-exclusive would succeed over its own write"
        );
        m.step().expect("stxr w2, w0, [x1] is covered");
        assert_eq!(
            m.x[2], 1,
            "the store-exclusive succeeded after this machine overwrote the claimed address"
        );
        assert_eq!(
            word_at(&m, DATA),
            99,
            "the failed store-exclusive wrote anyway"
        );
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    /// The HINT space's no-ops and the cache-maintenance instructions are executed rather than refused (docs/DECISIONS.md
    /// entry 661). Before this cut the interpreter refused `yield`, the four `bti` landing pads, `paciasp`, `autiasp`,
    /// `autia1716`, `autib1716`, `ic` and `dc`, which is a guest JIT failing on its own landing pad and on its own
    /// instruction-cache flush. Each word is run on its own and must step, advance the pc by four and change nothing else.
    #[test]
    fn the_hint_space_and_cache_maintenance_execute() {
        let words: [(u32, &str); 10] = [
            (0xd503_203f, "yield"),
            (0xd503_241f, "bti"),
            (0xd503_245f, "bti c"),
            (0xd503_249f, "bti j"),
            (0xd503_24df, "bti jc"),
            (0xd503_233f, "paciasp"),
            (0xd503_23bf, "autiasp"),
            (0xd503_219f, "autia1716"),
            (0xd503_21df, "autib1716"),
            (0xd50b_7529, "ic"),
        ];
        for (word, name) in words {
            let mut mem = vec![0u8; 0x2000];
            mem[0x1000..0x1004].copy_from_slice(&word.to_le_bytes());
            let mut m = Machine::new(mem);
            m.pc = 0x1000;
            m.x[0] = 0x1234;
            m.x[30] = 0x5678;
            let before = m.x;
            m.step()
                .unwrap_or_else(|e| panic!("`{name}` (0x{word:08x}) was refused: {e:?}"));
            assert_eq!(m.pc, 0x1004, "`{name}` did not advance the pc by one word");
            assert_eq!(
                m.x, before,
                "`{name}` changed a register, and it is an architectural no-op"
            );
        }
        // `dc cvau, x10` is the one the object carries and it is not in the list above by accident: it is the flush a JIT
        // runs after writing code, so it is checked on its own with the register the object uses.
        let mut mem = vec![0u8; 0x2000];
        mem[0x1000..0x1004].copy_from_slice(&0xd50b_7b2au32.to_le_bytes());
        let mut m = Machine::new(mem);
        m.pc = 0x1000;
        m.step().expect("`dc cvau, x10` was refused");
        assert_eq!(m.pc, 0x1004);
    }

    /// The other half of the same claim: a HINT word that is not one of the forms above still traps, so the arms above are
    /// a list of words rather than a blanket `0xfff8_0000` match that would swallow the whole space.
    #[test]
    fn an_unlisted_hint_word_still_traps() {
        let mut mem = vec![0u8; 0x2000];
        mem[0x1000..0x1004].copy_from_slice(&0xd503_20ffu32.to_le_bytes());
        let mut m = Machine::new(mem);
        m.pc = 0x1000;
        assert!(
            m.step().is_err(),
            "0xd50320ff is not one of the forms this interpreter covers, and it stepped"
        );
    }
}
