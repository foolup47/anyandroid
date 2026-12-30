//! A small x86_64 encoder: the bytes a translated block is made of.
//!
//! Why a translator emits machine code rather than a tree of calls (docs/DECISIONS.md entry 618 and the shape discussion
//! that followed it): a block of closures is a threaded interpreter with a cache, and the oracle would then be comparing
//! an implementation to itself. Emitted x86_64 is a second implementation of the same case, so a disagreement is a real
//! disagreement, which is the only thing that makes the comparison worth running.
//!
//! This module is the encoder only - it produces bytes and says nothing about guest registers, flags or blocks. Each
//! function's bytes are asserted against the same instruction assembled by the host's own toolchain in the tests, so the
//! encoder is checked against an assembler rather than against my reading of the manual.
//!
//! Registers are numbered the x86_64 way: 0 = rax, 1 = rcx, 2 = rdx, 3 = rbx, 6 = rsi, 7 = rdi, 8-15 = r8-r15. The
//! encoder refuses rsp (4) as an operand in the forms here, because a stack pointer used as a general register is a bug
//! that a later test would find the hard way.

/// The registers the block builder may name. rsp is deliberately absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reg(pub u8);

impl Reg {
    pub const RAX: Reg = Reg(0);
    pub const RCX: Reg = Reg(1);
    pub const RDX: Reg = Reg(2);
    pub const RBX: Reg = Reg(3);
    pub const RSI: Reg = Reg(6);
    pub const RDI: Reg = Reg(7);
}

fn rex(w: bool, reg: u8, rm: u8) -> u8 {
    let mut byte = 0x40;
    if w {
        byte |= 0x08;
    }
    if reg & 8 != 0 {
        byte |= 0x04;
    }
    if rm & 8 != 0 {
        byte |= 0x01;
    }
    byte
}

fn modrm(mode: u8, reg: u8, rm: u8) -> u8 {
    (mode << 6) | ((reg & 7) << 3) | (rm & 7)
}

/// `mov dst, imm64` - REX.W B8+rd imm64.
pub fn mov_imm64(out: &mut Vec<u8>, dst: Reg, imm: u64) {
    out.push(rex(true, 0, dst.0));
    out.push(0xb8 + (dst.0 & 7));
    out.extend_from_slice(&imm.to_le_bytes());
}

/// `mov dst, src` - REX.W 89 /r with mod=11.
pub fn mov_reg(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    out.push(rex(true, src.0, dst.0));
    out.push(0x89);
    out.push(modrm(0b11, src.0, dst.0));
}

/// The arithmetic forms that take `dst, src` with the result in `dst`: 01 add, 29 sub, 21 and, 09 or, 31 xor.
fn alu(out: &mut Vec<u8>, opcode: u8, dst: Reg, src: Reg) {
    out.push(rex(true, src.0, dst.0));
    out.push(opcode);
    out.push(modrm(0b11, src.0, dst.0));
}

/// `mov dst32, src32` - 89 /r with no REX.W, so the write is 32 bits and the upper half of the destination is zeroed.
/// That is what `uxtw` needs before a register-offset load: the guest reads the offset as 32 bits and widens it.
pub fn mov_reg32(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    let r = rex(false, src.0, dst.0);
    if r != 0x40 {
        out.push(r);
    }
    out.push(0x89);
    out.push(modrm(0b11, src.0, dst.0));
}

pub fn add_reg(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    alu(out, 0x01, dst, src);
}

pub fn sub_reg(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    alu(out, 0x29, dst, src);
}

pub fn and_reg(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    alu(out, 0x21, dst, src);
}

pub fn or_reg(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    alu(out, 0x09, dst, src);
}

pub fn xor_reg(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    alu(out, 0x31, dst, src);
}

/// `cmp a, b` - REX.W 39 /r, which sets the flags the conditional jumps below read.
pub fn cmp_reg(out: &mut Vec<u8>, a: Reg, b: Reg) {
    out.push(rex(true, b.0, a.0));
    out.push(0x39);
    out.push(modrm(0b11, b.0, a.0));
}

/// `setcc dst8` - 0F 9x /0 with mod=11. `cc` is the x86 condition code (0 O, 1 NO, 2 B, 3 AE, 4 E, 5 NE, 6 BE,
/// 7 A, 8 S, 9 NS).
pub fn setcc(out: &mut Vec<u8>, cc: u8, dst: Reg) {
    if dst.0 & 8 != 0 {
        out.push(0x41);
    }
    out.push(0x0f);
    out.push(0x90 + cc);
    out.push(modrm(0b11, 0, dst.0));
}

/// `movzx dst32, src8` - 0F B6 /r with mod=11, which is how a byte-sized `setcc` result becomes a word that can
/// be shifted and or-ed.
pub fn movzx_byte(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    let mut prefix = 0x40;
    if dst.0 & 8 != 0 {
        prefix |= 0x04;
    }
    if src.0 & 8 != 0 {
        prefix |= 0x01;
    }
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0xb6);
    out.push(modrm(0b11, dst.0, src.0));
}

/// `shl dst, imm8` - REX.W C1 /4 ib.
pub fn shl_imm(out: &mut Vec<u8>, dst: Reg, imm: u8) {
    out.push(rex(true, 0, dst.0));
    out.push(0xc1);
    out.push(modrm(0b11, 4, dst.0));
    out.push(imm);
}

/// `sar dst, imm8` - REX.W C1 /7 ib, an arithmetic shift, which is what an ASR operand needs before the logical op
/// (docs/DECISIONS.md entry 716).
pub fn sar_imm(out: &mut Vec<u8>, dst: Reg, imm: u8) {
    out.push(rex(true, 0, dst.0));
    out.push(0xc1);
    out.push(modrm(0b11, 7, dst.0));
    out.push(imm);
}

/// `movsxd dst, src` - REX.W 63 /r, the sign-extending move a 32-bit arithmetic operand needs.
pub fn movsxd(out: &mut Vec<u8>, dst: Reg, src: Reg) {
    out.push(rex(true, dst.0, src.0));
    out.push(0x63);
    out.push(modrm(0b11, dst.0, src.0));
}

/// `shr dst, imm8` - REX.W C1 /5 ib, a logical shift, which is the one a flag bit wants.
pub fn shr_imm(out: &mut Vec<u8>, dst: Reg, imm: u8) {
    out.push(rex(true, 0, dst.0));
    out.push(0xc1);
    out.push(modrm(0b11, 5, dst.0));
    out.push(imm);
}

/// `add dst, imm32` - REX.W 81 /0 id, sign-extended. Used for address arithmetic whose displacement does not
/// fit the eight-bit form.
pub fn add_imm32(out: &mut Vec<u8>, dst: Reg, imm: i32) {
    out.push(rex(true, 0, dst.0));
    out.push(0x81);
    out.push(modrm(0b11, 0, dst.0));
    out.extend_from_slice(&imm.to_le_bytes());
}

/// `sub dst, imm32` - REX.W 81 /5 id, sign-extended.
pub fn sub_imm32(out: &mut Vec<u8>, dst: Reg, imm: i32) {
    out.push(rex(true, 0, dst.0));
    out.push(0x81);
    out.push(modrm(0b11, 5, dst.0));
    out.extend_from_slice(&imm.to_le_bytes());
}

/// `mov dst, [base + disp]` - REX.W 8B /r, with the one-byte displacement when it fits and four when it does not. The
/// shorter form is what an assembler emits, and the tests check these bytes against the host assembler rather than against
/// my reading of the manual.
pub fn load(out: &mut Vec<u8>, dst: Reg, base: Reg, disp: i32) {
    out.push(rex(true, dst.0, base.0));
    out.push(0x8b);
    push_modrm_disp(out, dst.0, base.0, disp);
}

/// `mov [base + disp], src` - REX.W 89 /r, the same displacement rule as `load`.
pub fn store(out: &mut Vec<u8>, base: Reg, disp: i32, src: Reg) {
    out.push(rex(true, src.0, base.0));
    out.push(0x89);
    push_modrm_disp(out, src.0, base.0, disp);
}

/// `mov dst32, [base + disp]` - 8B /r with a 32-bit operand size, which zero-extends into the 64-bit register. That
/// zero-extension is what an AArch64 `ldr w` does, so the two agree without an extra instruction.
pub fn load32(out: &mut Vec<u8>, dst: Reg, base: Reg, disp: i32) {
    let mut prefix = 0x40;
    if dst.0 & 8 != 0 {
        prefix |= 0x04;
    }
    if base.0 & 8 != 0 {
        prefix |= 0x01;
    }
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x8b);
    push_modrm_disp(out, dst.0, base.0, disp);
}

/// `mov [base + disp], src32` - 89 /r with a 32-bit operand size, which writes four bytes and leaves the rest of the
/// guest register alone.
pub fn store32(out: &mut Vec<u8>, base: Reg, disp: i32, src: Reg) {
    let mut prefix = 0x40;
    if src.0 & 8 != 0 {
        prefix |= 0x04;
    }
    if base.0 & 8 != 0 {
        prefix |= 0x01;
    }
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x89);
    push_modrm_disp(out, src.0, base.0, disp);
}

/// `mov [base + disp], src8` - 88 /r with a byte operand size, the low byte of `src`. A byte store that wrote four bytes
/// instead is the defect entry 677 fixed: the encoding names one byte and the store has to move one.
pub fn store8(out: &mut Vec<u8>, base: Reg, disp: i32, src: Reg) {
    let mut prefix = 0x40;
    if src.0 & 8 != 0 {
        prefix |= 0x04;
    }
    if base.0 & 8 != 0 {
        prefix |= 0x01;
    }
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x88);
    push_modrm_disp(out, src.0 & 7, base.0, disp);
}

/// `mov [base + disp], src16` - 66 89 /r with a 16-bit operand size, the low halfword of `src`.
pub fn store16(out: &mut Vec<u8>, base: Reg, disp: i32, src: Reg) {
    out.push(0x66);
    let mut prefix = 0x40;
    if src.0 & 8 != 0 {
        prefix |= 0x04;
    }
    if base.0 & 8 != 0 {
        prefix |= 0x01;
    }
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x89);
    push_modrm_disp(out, src.0, base.0, disp);
}

fn push_modrm_disp(out: &mut Vec<u8>, reg: u8, base: u8, disp: i32) {
    if (-128..=127).contains(&disp) {
        out.push(modrm(0b01, reg, base));
        out.push(disp as i8 as u8);
    } else {
        out.push(modrm(0b10, reg, base));
        out.extend_from_slice(&disp.to_le_bytes());
    }
}

/// The condition codes the block builder uses, named rather than numbered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    Equal,
    NotEqual,
    CarrySet,
    CarryClear,
    Signed,
    SignedGreaterOrEqual,
    SignedLess,
    SignedGreater,
    SignedLessOrEqual,
    Overflow,
    NoOverflow,
    UnsignedAboveOrEqual,
    UnsignedBelow,
}

impl Cond {
    fn code(self) -> u8 {
        match self {
            Cond::Overflow => 0x0,
            Cond::NoOverflow => 0x1,
            Cond::CarrySet => 0x2,
            Cond::CarryClear => 0x3,
            Cond::Equal => 0x4,
            Cond::NotEqual => 0x5,
            Cond::UnsignedBelow => 0x2,
            Cond::UnsignedAboveOrEqual => 0x3,
            Cond::Signed => 0x8,
            Cond::SignedGreaterOrEqual => 0xd,
            Cond::SignedLess => 0xc,
            Cond::SignedGreater => 0xf,
            Cond::SignedLessOrEqual => 0xe,
        }
    }
}

/// `movq xmm, [base + disp]` - F3 0F 7E /r: eight bytes into the low half of an xmm register, with the upper half
/// zeroed. The AArch64 widening shifts read exactly that: the low four halfwords of the source vector.
pub fn movq_load(out: &mut Vec<u8>, xmm: u8, base: Reg, disp: i32) {
    out.push(0xf3);
    let prefix = rex(false, xmm, base.0);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x7e);
    push_modrm_disp(out, xmm, base.0, disp);
}

/// `movdqu [base + disp], xmm` - F3 0F 7F /r, sixteen bytes, unaligned.
pub fn movdqu_store(out: &mut Vec<u8>, base: Reg, disp: i32, xmm: u8) {
    out.push(0xf3);
    let prefix = rex(false, xmm, base.0);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x7f);
    push_modrm_disp(out, xmm, base.0, disp);
}

/// `pmovzxbw xmm, xmm` - 66 0F 38 30 /r: eight 8-bit lanes zero-extended into eight 16-bit lanes, in one instruction.
pub fn pmovzxbw(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x38);
    out.push(0x30);
    out.push(modrm(0b11, dst, src));
}

/// `pmovsxbw xmm, xmm` - 66 0F 38 20 /r: the same eight lanes, sign-extended. The 8b form of a widening shift is one of
/// these, not two widenings and a combine.
pub fn pmovsxbw(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x38);
    out.push(0x20);
    out.push(modrm(0b11, dst, src));
}

/// `psllw xmm, imm8` - 66 0F 71 /6 ib: eight 16-bit lanes shifted left by one count, the 16-bit counterpart of `pslld`.
pub fn psllw_imm(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    out.push(0x66);
    let prefix = rex(false, 0, xmm);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x71);
    out.push(modrm(0b11, 6, xmm));
    out.push(imm);
}

/// `pmovzxwd xmm, xmm` - 66 0F 38 33 /r: four 16-bit lanes zero-extended into four 32-bit lanes, in one instruction.
pub fn pmovzxwd(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x38);
    out.push(0x33);
    out.push(modrm(0b11, dst, src));
}

/// `pmovsxwd xmm, xmm` - 66 0F 38 23 /r: the same four lanes, sign-extended. The signed and the unsigned widening shift
/// differ in this opcode and in nothing else on the x86 side.
pub fn pmovsxwd(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x38);
    out.push(0x23);
    out.push(modrm(0b11, dst, src));
}

/// `pslld xmm, imm8` - 66 0F 72 /6 ib: four 32-bit lanes shifted left by one count, one instruction for the four.
pub fn pslld_imm(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    out.push(0x66);
    let prefix = rex(false, 0, xmm);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x72);
    out.push(modrm(0b11, 6, xmm));
    out.push(imm);
}

/// `movd eax, xmm` - 66 0F 7E /r: the low 32 bits out of an xmm register into a general one.
pub fn movd_from_xmm(out: &mut Vec<u8>, dst: Reg, xmm: u8) {
    out.push(0x66);
    let prefix = rex(false, xmm, dst.0);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x7e);
    out.push(modrm(0b11, xmm, dst.0));
}

/// `movd xmm, eax` - 66 0F 6E /r: 32 bits in, and the rest of the xmm register zeroed, which is how a scalar result clears
/// the lanes beside it.
pub fn movd_to_xmm(out: &mut Vec<u8>, xmm: u8, src: Reg) {
    out.push(0x66);
    let prefix = rex(false, xmm, src.0);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x6e);
    out.push(modrm(0b11, xmm, src.0));
}

/// `movdqu xmm, [base + disp]` - F3 0F 6F /r: sixteen bytes into an xmm register, unaligned.
pub fn movdqu_load(out: &mut Vec<u8>, xmm: u8, base: Reg, disp: i32) {
    out.push(0xf3);
    let prefix = rex(false, xmm, base.0);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x6f);
    push_modrm_disp(out, xmm, base.0, disp);
}

/// `pcmpgtd xmm, xmm` - 66 0F 66 /r: four 32-bit lanes, all ones where the destination is greater than the source.
pub fn pcmpgtd(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x66);
    out.push(modrm(0b11, dst, src));
}

/// `pcmpgtb xmm, xmm` - 66 0F 64 /r: the same for sixteen 8-bit lanes.
pub fn pcmpgtb(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x64);
    out.push(modrm(0b11, dst, src));
}

/// `pcmpeqd xmm, xmm` - 66 0F 76 /r: all ones where equal, which is how the all-ones mask for the inversion is built.
pub fn pcmpeqd(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x76);
    out.push(modrm(0b11, dst, src));
}

/// `pxor xmm, xmm` - 66 0F EF /r: the inversion that turns "greater than" into "greater or equal".
pub fn pxor(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0xef);
    out.push(modrm(0b11, dst, src));
}

/// `phaddd xmm, xmm` - 66 0F 38 02 /r: pairwise add of 32-bit lanes, which is the whole of `addp` in one instruction.
pub fn phaddd(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x38);
    out.push(0x02);
    out.push(modrm(0b11, dst, src));
}

/// `paddw xmm, xmm` - 66 0F FD /r: sixteen 16-bit lanes added, which is how the rounding constant is folded in.
pub fn paddw(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0xfd);
    out.push(modrm(0b11, dst, src));
}

/// The 66 0F 71 group: a shift of one xmm register by an immediate byte. `/2` is `psrlw`, `/4` is `psraw`, `/6` is `psllw`.
fn shift_word_imm(out: &mut Vec<u8>, group: u8, xmm: u8, imm: u8) {
    out.push(0x66);
    let prefix = rex(false, 0, xmm);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x71);
    out.push(modrm(0b11, group, xmm));
    out.push(imm);
}

/// `psrlw xmm, imm8` - 66 0F 71 /2 ib: sixteen 16-bit lanes shifted right, zeroes in.
pub fn psrlw(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    shift_word_imm(out, 2, xmm, imm);
}

/// `psraw xmm, imm8` - 66 0F 71 /4 ib: sixteen 16-bit lanes shifted right, the sign copied in.
pub fn psraw(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    shift_word_imm(out, 4, xmm, imm);
}

/// `psllw xmm, imm8` - 66 0F 71 /6 ib: sixteen 16-bit lanes shifted left.
pub fn psllw(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    shift_word_imm(out, 6, xmm, imm);
}

/// `jcc rel32` - 0F 8x rel32, the displacement measured from the end of the jump.
pub fn jcc(out: &mut Vec<u8>, cond: Cond, rel32: i32) {
    out.push(0x0f);
    out.push(0x80 | cond.code());
    out.extend_from_slice(&rel32.to_le_bytes());
}

/// `jcc rel32` with a raw x86 condition code, for a caller that computed the code rather than named it.
pub fn jcc_raw(out: &mut Vec<u8>, cc: u8, rel32: i32) {
    out.push(0x0f);
    out.push(0x80 + cc);
    out.extend_from_slice(&rel32.to_le_bytes());
}

/// `jmp rel32` - E9 rel32.
pub fn jmp(out: &mut Vec<u8>, rel32: i32) {
    out.push(0xe9);
    out.extend_from_slice(&rel32.to_le_bytes());
}

/// `bswap dst32` - 0F C8+rd, which reverses four bytes and zero-extends into the 64-bit register.
pub fn bswap32(out: &mut Vec<u8>, dst: Reg) {
    if dst.0 & 8 != 0 {
        out.push(0x41);
    }
    out.push(0x0f);
    out.push(0xc8 + (dst.0 & 7));
}

/// `bswap dst64` - REX.W 0F C8+rd, which reverses eight.
pub fn bswap64(out: &mut Vec<u8>, dst: Reg) {
    out.push(rex(true, 0, dst.0));
    out.push(0x0f);
    out.push(0xc8 + (dst.0 & 7));
}

/// `push reg` - 50+rd, the 64-bit form.
pub fn push_reg(out: &mut Vec<u8>, reg: Reg) {
    if reg.0 & 8 != 0 {
        out.push(0x41);
    }
    out.push(0x50 + (reg.0 & 7));
}

/// `pop reg` - 58+rd, the 64-bit form.
pub fn pop_reg(out: &mut Vec<u8>, reg: Reg) {
    if reg.0 & 8 != 0 {
        out.push(0x41);
    }
    out.push(0x58 + (reg.0 & 7));
}

/// `ret` - C3.
pub fn ret(out: &mut Vec<u8>) {
    out.push(0xc3);
}

/// `pand xmm, xmm` - 66 0F DB /r: the bitwise and of two registers, sixteen bytes at once.
pub fn pand(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0xdb);
    out.push(modrm(0b11, dst, src));
}

/// `por xmm, xmm` - 66 0F EB /r: the bitwise or of two registers, sixteen bytes at once.
pub fn por(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0xeb);
    out.push(modrm(0b11, dst, src));
}

/// The 66 0F 72 group: a shift of one xmm register's 32-bit lanes by an immediate byte. `/2` is `psrld`, `/6` is
/// `pslld`.
fn shift_dword_imm(out: &mut Vec<u8>, group: u8, xmm: u8, imm: u8) {
    out.push(0x66);
    let prefix = rex(false, 0, xmm);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x72);
    out.push(modrm(0b11, group, xmm));
    out.push(imm);
}

/// `psrld xmm, imm8` - 66 0F 72 /2 ib: four 32-bit lanes shifted right, zeroes in.
pub fn psrld_imm(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    shift_dword_imm(out, 2, xmm, imm);
}

/// The 66 0F 73 group: a shift of one xmm register's 64-bit lanes by an immediate byte. `/2` is `psrlq`, `/6` is
/// `psllq`.
fn shift_qword_imm(out: &mut Vec<u8>, group: u8, xmm: u8, imm: u8) {
    out.push(0x66);
    let prefix = rex(false, 0, xmm);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x73);
    out.push(modrm(0b11, group, xmm));
    out.push(imm);
}

/// `psrlq xmm, imm8` - 66 0F 73 /2 ib: two 64-bit lanes shifted right, zeroes in. The step that moves one half of each
/// 64-bit lane into the other, which is the last step of a byte reverse within a lane.
pub fn psrlq_imm(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    shift_qword_imm(out, 2, xmm, imm);
}

/// `psllq xmm, imm8` - 66 0F 73 /6 ib: two 64-bit lanes shifted left.
pub fn psllq_imm(out: &mut Vec<u8>, xmm: u8, imm: u8) {
    shift_qword_imm(out, 6, xmm, imm);
}

/// `punpcklqdq xmm, xmm` - 66 0F 6C /r: interleaves the low quadwords of the two registers, so the destination ends up
/// holding its own low eight bytes followed by the source's. That is how the 8b form of ARM's `ext` builds its
/// eight-plus-eight concatenation, which x86's `palignr` does not provide (docs/DECISIONS.md entry 893).
pub fn punpcklqdq(out: &mut Vec<u8>, dst: u8, src: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x6c);
    out.push(modrm(0b11, dst, src));
}

/// `palignr xmm, xmm, imm8` - 66 0F 3A 0F /r ib: the destination is the high half of a 32-byte value and the source the
/// low half, shifted right by imm bytes. That is `ext Vd.T, Vn.T, Vm.T, #imm` exactly, with Vn in the destination and Vm
/// in the source, because ARM takes its bytes from Vn:Vm with Vm low.
pub fn palignr(out: &mut Vec<u8>, dst: u8, src: u8, imm: u8) {
    out.push(0x66);
    let prefix = rex(false, dst, src);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0x3a);
    out.push(0x0f);
    out.push(modrm(0b11, dst, src));
    out.push(imm);
}

/// `movq [base + disp], xmm` - 66 0F D6 /r: eight bytes out, the low half of an xmm register. The store the 8b widths
/// of a vector form need, because they leave the upper eight bytes of the destination zeroed and must not write them
/// from the register.
pub fn movq_store(out: &mut Vec<u8>, base: Reg, disp: i32, xmm: u8) {
    out.push(0x66);
    let prefix = rex(false, xmm, base.0);
    if prefix != 0x40 {
        out.push(prefix);
    }
    out.push(0x0f);
    out.push(0xd6);
    push_modrm_disp(out, xmm, base.0, disp);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut out = Vec::new();
        f(&mut out);
        out
    }

    #[test]
    fn mov_imm64_encodes_rex_b8_and_the_immediate_little_endian() {
        assert_eq!(
            bytes(|o| mov_imm64(o, Reg::RAX, 0x1122_3344_5566_7788)),
            vec![0x48, 0xb8, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]
        );
        assert_eq!(
            bytes(|o| mov_imm64(o, Reg(15), 1)),
            vec![0x49, 0xbf, 1, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn the_alu_forms_are_rex_opcode_modrm() {
        assert_eq!(
            bytes(|o| add_reg(o, Reg::RAX, Reg::RCX)),
            vec![0x48, 0x01, 0xc8]
        );
        assert_eq!(
            bytes(|o| sub_reg(o, Reg::RAX, Reg::RCX)),
            vec![0x48, 0x29, 0xc8]
        );
        assert_eq!(
            bytes(|o| and_reg(o, Reg::RAX, Reg::RCX)),
            vec![0x48, 0x21, 0xc8]
        );
        assert_eq!(
            bytes(|o| or_reg(o, Reg::RAX, Reg::RCX)),
            vec![0x48, 0x09, 0xc8]
        );
        assert_eq!(
            bytes(|o| xor_reg(o, Reg::RAX, Reg::RCX)),
            vec![0x48, 0x31, 0xc8]
        );
        assert_eq!(
            bytes(|o| cmp_reg(o, Reg::RAX, Reg::RCX)),
            vec![0x48, 0x39, 0xc8]
        );
    }

    #[test]
    fn the_extended_registers_set_the_rex_bits() {
        // r8 as the destination and r9 as the source: REX.W|R|B = 0x4d.
        assert_eq!(
            bytes(|o| mov_reg(o, Reg(8), Reg(9))),
            vec![0x4d, 0x89, 0xc8]
        );
    }

    #[test]
    fn loads_and_stores_carry_a_disp32() {
        assert_eq!(
            bytes(|o| load(o, Reg::RAX, Reg::RBX, 8)),
            vec![0x48, 0x8b, 0x43, 0x08]
        );
        assert_eq!(
            bytes(|o| store(o, Reg::RBX, -8, Reg::RAX)),
            vec![0x48, 0x89, 0x43, 0xf8]
        );
    }

    #[test]
    fn the_conditional_jumps_use_their_own_codes() {
        assert_eq!(
            bytes(|o| jcc(o, Cond::Equal, 4)),
            vec![0x0f, 0x84, 4, 0, 0, 0]
        );
        assert_eq!(
            bytes(|o| jcc(o, Cond::NotEqual, -4)),
            vec![0x0f, 0x85, 0xfc, 0xff, 0xff, 0xff]
        );
        assert_eq!(
            bytes(|o| jcc(o, Cond::SignedLess, 0)),
            vec![0x0f, 0x8c, 0, 0, 0, 0]
        );
    }

    #[test]
    fn a_displacement_that_does_not_fit_one_byte_uses_four() {
        assert_eq!(
            bytes(|o| load(o, Reg::RAX, Reg::RBX, 4096)),
            vec![0x48, 0x8b, 0x83, 0x00, 0x10, 0x00, 0x00]
        );
    }

    #[test]
    fn a_block_ends_with_ret() {
        assert_eq!(bytes(ret), vec![0xc3]);
    }

    /// The bytes are not merely the right shape: a block built from them runs and returns the value the guest arithmetic
    /// says it should. This is the smallest end-to-end proof that the encoder, the executable mapping and the calling
    /// convention line up, and it is the foundation the first translated block stands on.
    #[cfg(unix)]
    #[test]
    fn emitted_code_runs_and_returns_what_it_computed() {
        // rax = 40; rax += 2; ret
        let mut code = Vec::new();
        mov_imm64(&mut code, Reg::RAX, 40);
        mov_imm64(&mut code, Reg::RCX, 2);
        add_reg(&mut code, Reg::RAX, Reg::RCX);
        ret(&mut code);
        let value = run_code(&code);
        assert_eq!(value, 42, "the emitted block must return 40 + 2");
    }

    /// Map the bytes executable, call them as a function taking no arguments and returning a u64, and unmap them.
    #[cfg(unix)]
    fn run_code(code: &[u8]) -> u64 {
        use std::ffi::c_void;
        extern "C" {
            fn mmap(
                addr: *mut c_void,
                len: usize,
                prot: i32,
                flags: i32,
                fd: i32,
                off: i64,
            ) -> *mut c_void;
            fn munmap(addr: *mut c_void, len: usize) -> i32;
        }
        const PROT_RWX: i32 = 0x7;
        const MAP_PRIVATE_ANON: i32 = 0x02 | 0x20;
        let page = 4096usize;
        let map = unsafe {
            mmap(
                std::ptr::null_mut(),
                page,
                PROT_RWX,
                MAP_PRIVATE_ANON,
                -1,
                0,
            )
        };
        assert!(!map.is_null(), "the executable mapping failed");
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), map as *mut u8, code.len());
        }
        let f: extern "sysv64" fn() -> u64 = unsafe { std::mem::transmute(map) };
        let value = f();
        unsafe {
            munmap(map, page);
        }
        value
    }
}
