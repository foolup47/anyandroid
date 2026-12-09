//! AArch64 execution layer, rung B1 of docs/PLAN-M6.md section 4: an interpreter over the base
//! integer encoding groups, and nothing else.
//!
//! The point of this crate is not that a guest program runs. It is that its results equal the
//! oracle's, so every group added here has a fixture whose registers and flags are compared against
//! `qemu-aarch64` running the same instructions. A group that is not in this file is a group that
//! traps with the address and the word, which is the only honest way to say "not implemented yet".
//!
//! Covered here: data processing immediate (add/sub, logical, move wide, bitfield), data processing
//! register (add/sub shifted, logical shifted, conditional select, two-source shifts and divides,
//! three-source multiply), and branches (immediate, conditional, compare-and-branch, test-bit,
//! register). Not covered: loads and stores, extended-register forms, floating point, SIMD. Those
//! are later rungs and later bundles, and each one arrives with its own oracle fixture.
//!
//! Registers: `x[31]` is the stack pointer and is never read as `XZR`; in the data-processing
//! instructions below register 31 reads as zero and discards a write, which is what those
//! instructions do with it. Nothing here uses the stack pointer, so the distinction is recorded
//! rather than exercised.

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
    /// Flat memory, addressed by byte.
    pub mem: Vec<u8>,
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

impl Machine {
    pub fn new(mem: Vec<u8>) -> Machine {
        Machine {
            x: [0; 31],
            sp: 0,
            nzcv: 0,
            pc: 0,
            mem,
        }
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
        if a + 4 > self.mem.len() {
            return Err(Trap::Fault {
                pc: self.pc,
                addr: at,
                len: 4,
            });
        }
        Ok(u32::from_le_bytes([
            self.mem[a],
            self.mem[a + 1],
            self.mem[a + 2],
            self.mem[a + 3],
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

            // Add/subtract (immediate): sf op S 100010 sh imm12 Rn Rd
            _ if insn & 0x1f00_0000 == 0x1100_0000 => {
                let op = insn >> 30 & 1 == 1;
                let s = insn >> 29 & 1 == 1;
                let sh = insn >> 22 & 1;
                let imm12 = (insn >> 10) & 0xfff;
                let rn = (insn >> 5) & 0x1f;
                let rd = insn & 0x1f;
                let imm = (imm12 as u64) << (12 * sh);
                let a = self.r(rn) & mask;
                let (res, carry, ovf) = if op {
                    Self::sub_flags(a, imm, width)
                } else {
                    Self::add_flags(a, imm, width)
                };
                let res = res & mask;
                self.w(rd, res);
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
                let rn = (insn >> 5) & 0x1f;
                self.x[30] = next;
                set_pc = Some(self.r(rn));
            }
            _ if insn & 0xffff_fc1f == 0xd65f_0000 => {
                let rn = (insn >> 5) & 0x1f;
                set_pc = Some(self.r(rn));
            }

            _ => return Err(Trap::Unimplemented { pc, word: insn }),
        }

        self.pc = set_pc.unwrap_or(next);
        Ok(())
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
        // The field is `imms - immr + 1` bits when `imms >= immr`; otherwise the source is rotated
        // right first and the field wraps through the top, which is what LSL #n encodes as.
        let (bits, rotated) = if imms >= immr {
            (imms - immr + 1, src & mask)
        } else {
            let r = if width == 64 {
                src.rotate_right(immr)
            } else {
                ((src as u32).rotate_right(immr) as u64) & mask
            };
            (imms + 1 + (width - immr), r)
        };
        let field = if imms >= immr {
            (rotated >> immr)
                & if bits >= width {
                    mask
                } else {
                    (1u64 << bits) - 1
                }
        } else if bits >= width {
            rotated
        } else {
            rotated & ((1u64 << bits) - 1)
        };
        let out = match opc {
            0b00 => Self::sx(field, bits.min(width)) as u64 & mask, // SBFM
            0b10 => field,                                          // UBFM
            _ => return None,                                       // BFM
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
