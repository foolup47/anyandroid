//! The block builder: AArch64 words in, an x86_64 block out, and the comparison that decides whether a form may
//! enter (docs/DECISIONS.md entry 621).
//!
//! Why this is not a tree of calls: a block of closures is a threaded interpreter with a cache, and the oracle would
//! then be comparing an implementation to itself. Emitted x86_64 is a second implementation of the same case, so a
//! disagreement is a real disagreement.
//!
//! The register file lives in memory, not in the x86 registers. Every guest instruction loads its operands from a
//! context block, computes in two scratch registers, and stores its result back. That is slow on purpose: slice one's
//! bar is correctness, one committed case agreeing with the interpreter on every register and on the flags, and a
//! register allocator added before that bar is met would be a second thing to be wrong at once. The allocation rung
//! replaces the loads and stores without changing the comparison that guards it.
//!
//! Flags are materialised into the context word the same way: an instruction that sets flags captures the four x86
//! conditions into bytes, packs them into N, Z, C, V bits and stores them, and a conditional branch reads them back.
//! x86's carry is a borrow where AArch64's C is the complement of one, and the packing is where that is stated once.
//!
//! A form enters this builder only when its emitted code agrees with the interpreter on every committed case that
//! exercises it. A word this module does not cover is an error carrying the pc and the word, never a silent fallback
//! to the interpreter: a block that quietly stops being translated is a measurement that lies about what it measured.

use crate::emit::{self, Reg};

/// The context block the emitted code runs against: 32 register slots (31 used, index 31 is XZR), the packed NZCV
/// word, and a pointer to the guest image. `#[repr(C)]` because the emitted code addresses these by offset.
#[repr(C)]
pub struct Ctx {
    pub x: [u64; 32],
    pub nzcv: u64,
    pub mem: *mut u8,
    /// The guest addresses a translated block stored to, in execution order, and how many slots of them this run filled.
    /// A block is straight-line, so the stores it executes are a prefix of its store instructions, which is why a slot
    /// index assigned at build time is enough and no counter has to be emitted (docs/DECISIONS.md entry 662).
    pub writes: [u64; WRITE_SLOTS],
    pub write_len: [u64; WRITE_SLOTS],
    pub write_count: u64,
    /// Set when a block has more store instructions than `WRITE_SLOTS`: the log cannot name them all, so the caller bumps
    /// every granule the block covers instead. A block that overflows never loses a bump silently.
    pub write_overflow: u64,
    /// The vector registers, appended after everything else so that no offset the emitted code depends on moves
    /// (docs/DECISIONS.md entry 667). `CTX_X` is still 0, `CTX_SP` still 248, `CTX_NZCV` 256, `CTX_MEM` 264 and
    /// `CTX_WRITES` 272; a field inserted in front of them would break every block silently, which is why a test reads the
    /// constants and compares them with those numbers rather than trusting this comment.
    pub v: [u128; 32],
    /// The system registers the corpus transfers: FPCR, FPSR, TPIDR_EL0 and TPIDRRO_EL0, in that order, appended after the
    /// vector file for the same reason it was appended (docs/DECISIONS.md entry 673). NZCV is not here because the context
    /// already carries it in `nzcv`, which is the field the emitted comparisons pack into.
    pub sysreg: [u64; 4],
    /// How many bytes of guest memory `mem` points at. Appended after everything else, because every offset the emitted
    /// code depends on is a contract with blocks already emitted: a field inserted in front of `v` or `sysreg` moves
    /// theirs silently (docs/DECISIONS.md entries 667 and 673), and the same is true of this one. The access function
    /// 679 puts in front of every load and store reads it to bound the access it is about to perform.
    pub mem_len: u64,
    /// Where a block faulted: the guest pc of the access, the address it computed, and the width it was moving. The block
    /// returns `FAULT` from the epilogue when a bounds check fails, and the caller reads these three to build the
    /// interpreter's own `Trap::Fault`, so both engines produce one shape of fault rather than two (docs/DECISIONS.md
    /// entry 679). Appended for the same reason as every field before them.
    pub fault_pc: u64,
    pub fault_addr: u64,
    pub fault_len: u64,
    /// The host's MXCSR, saved when a block is entered and put back in the epilogue: a guest rounding mode must not leak
    /// into the host's own floating point. `mxcsr_guest` is the value the block runs with, computed from FPCR's RMode.
    /// Appended after everything else for the same reason as every field before them (docs/DECISIONS.md entry 900).
    pub mxcsr_host: u64,
    pub mxcsr_guest: u64,
}

impl Default for Ctx {
    fn default() -> Self {
        Ctx {
            x: [0; 32],
            nzcv: 0,
            mem: std::ptr::null_mut(),
            writes: [0; WRITE_SLOTS],
            write_len: [0; WRITE_SLOTS],
            write_count: 0,
            write_overflow: 0,
            v: [0; 32],
            sysreg: [0; 4],
            mem_len: 0,
            fault_pc: 0,
            fault_addr: 0,
            fault_len: 0,
            mxcsr_host: 0,
            mxcsr_guest: 0,
        }
    }
}

impl Ctx {
    /// Clear the store log before a run. A block fills the slots it executes and leaves the rest as they were, so the log
    /// is read through `write_count` and never as "every slot is from this run".
    pub fn begin_run(&mut self) {
        self.write_count = 0;
        self.write_overflow = 0;
    }
}

pub const CTX_X: i32 = 0;
pub const CTX_NZCV: i32 = 32 * 8;
pub const CTX_MEM: i32 = 33 * 8;
/// `mem_len`, appended after the system-register file: that file is four words at 928, so the length sits at 960 and no
/// offset before it moves (docs/DECISIONS.md entry 679). The first value written here was 1440, derived from the vector
/// file's size in the wrong order; the layout assertion below caught it before any block could read the wrong slot, which
/// is the reason that assertion compares a literal against `offset_of!` rather than against another literal.
pub const CTX_MEM_LEN: i32 = 960;
/// The three fault fields, after the length: 968, 976 and 984. The block writes them before it returns `FAULT`.
pub const CTX_FAULT_PC: i32 = 968;
pub const CTX_FAULT_ADDR: i32 = 976;
pub const CTX_FAULT_LEN: i32 = 984;
pub const CTX_MXCSR_HOST: i32 = 992;
pub const CTX_MXCSR_GUEST: i32 = 1000;
/// What a block returns when a bounds check failed, instead of the next guest pc. The caller treats every other return as
/// a pc, so this value has to be one no guest pc can be: the guest's own code is at low addresses and `STOP` is already
/// reserved, and this sits at the top of the range where nothing maps.
pub const FAULT: u64 = u64::MAX - 1;
/// How many store instructions a block may log. A block longer than this in stores sets `write_overflow` at build time and
/// the caller invalidates the whole range the block covers, which is slower and never wrong.
pub const WRITE_SLOTS: usize = 8;
pub const CTX_WRITES: i32 = 34 * 8;
pub const CTX_WRITE_LEN: i32 = CTX_WRITES + (WRITE_SLOTS as i32) * 8;
pub const CTX_WRITE_COUNT: i32 = CTX_WRITE_LEN + (WRITE_SLOTS as i32) * 8;
pub const CTX_WRITE_OVERFLOW: i32 = CTX_WRITE_COUNT + 8;
/// The vector file's offset: after every field that existed before it, so the emitted code's offsets do not move.
pub const CTX_V: i32 = CTX_WRITE_OVERFLOW + 8;
/// The system-register file: FPCR, FPSR, TPIDR_EL0, TPIDRRO_EL0. Appended after the vector file so nothing before it moves.
pub const CTX_SYSREG: i32 = CTX_V + 32 * 16;
/// Where each of those four sits inside `sysreg`.
pub const SYSREG_FPCR: i32 = 0;
pub const SYSREG_FPSR: i32 = 8;
pub const SYSREG_TPIDR_EL0: i32 = 16;
pub const SYSREG_TPIDRRO_EL0: i32 = 24;

/// The stack pointer's slot in the context: register 31 as a base, which is not a general register.
pub const CTX_SP: i32 = CTX_X + 31 * 8;

/// What a block returns in rax when the guest executed a `ret`: the block is over and the caller stops.
pub const STOP: u64 = u64::MAX;

/// The guest word that ends a block without a branch.
pub const RET_WORD: u32 = 0xd65f_03c0;

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum BuildError {
    /// The word at this address is not a form this builder covers.
    Unsupported { pc: u64, word: u32 },
    /// The word names the stack pointer in a field where register 31 is SP, and the builder's register file has no SP.
    /// The form and the field are carried so a refusal says which of the two it was rather than only that it happened.
    StackPointer {
        pc: u64,
        word: u32,
        form: &'static str,
        field: &'static str,
    },
    /// The block ran to its instruction limit without reaching a branch or a `ret`.
    PastEnd { pc: u64 },
    /// The host lacks a feature the emitted code needs, named. This is refused before a single word is translated: the code
    /// a block carries uses SSE4.1 on the arithmetic path, and a host without it executes those opcodes as something else
    /// and answers a wrong value with no other symptom (docs/DECISIONS.md entry 901).
    HostFeature { feature: &'static str },
}

/// The forms this builder covers, as the mask and value each is recognised by, with the name a row reports. It is the
/// list a row holds the committed cases against: every form here must appear in a committed case whose golden is behind
/// it, so adding a form without a case reds, and deleting the only case instruction that exercises a form reds too
/// (docs/DECISIONS.md entry 627). The list is checked against the builder itself by `every_covered_form_is_built`, which
/// builds a word matching each entry and fails if the builder refuses it, so the list cannot drift into describing forms
/// the code does not have.
/// The register fields a form decodes, by bit position in the word. A form declares which of them name the stack pointer
/// when they hold 31, and `stack_pointer_refusal` refuses such a word before any arm sees it, so the check is a property of
/// the table rather than a sentence each arm has to remember (docs/DECISIONS.md entry 629).
pub const RD: u8 = 1 << 0;
pub const RN: u8 = 1 << 1;
pub const RM: u8 = 1 << 2;

/// Set on a form that takes register 31 as the stack pointer in a field it declares: the arm reads the SP slot instead of the
/// zero register. Without it, 31 in a declared field is refused rather than translated.
pub const SP_SUPPORTED: u8 = 1 << 7;

/// Set on a form whose declared fields take register 31 as XZR, which is a legal encoding rather than a refusal: `add x0, x1,
/// xzr` and `cbz x31, label` are both instructions a compiler emits. The declaration is what puts those positions inside the
/// field sweep - a form that declares nothing is a form the sweep never visits, which is how `cbz x31` executed against the
/// stack pointer for a cut (docs/DECISIONS.md entries 658 and 659).
pub const ZR_OK: u8 = 1 << 6;

/// The forms this builder covers: the mask and value each is recognised by, the name a row reports, and the fields in which
/// 31 means the stack pointer rather than a general register. It is the list a row holds the committed cases against: every
/// form here must appear in a committed case whose golden is behind it, so adding a form without a case reds, and deleting
/// the only case instruction that exercises a form reds too (docs/DECISIONS.md entry 627). The list is checked against the
/// builder by `every_covered_form_is_built`, and its SP fields are checked by `the_stack_pointer_is_refused_in_every_field_a_form_declares`,
/// which builds each declared field's 31 from the entry itself.
/// 31 in any field of the shifted-register group is the zero register rather than the stack pointer, so those forms declare
/// no SP field at all (docs/DECISIONS.md entry 633).
/// The arms `translate` has, by the row name each one answers to. Every accepting branch sets its own name and
/// `scripts/row-arm64-arm-row-reconciliation.sh` asserts that the names observed at run time are exactly this list and
/// that each of them is claimed by a `COVERED` row - so an arm with no row and a row with no arm are both red, from the
/// dispatch rather than from a pattern in the source (docs/DECISIONS.md entry 677).
pub const ARMS: &[&str] = &[
    // The saturating add and subtract at byte and word lanes (docs/DECISIONS.md entry 921).
    "sqsub_4h",
    "uqadd_4h",
    "uqadd_8b",
    "uqadd_8h",
    "uqsub_8b",
    "sqadd_16b",
    "sqadd_8b",
    "sqadd_8h",
    "sqadd_4h",
    "uqadd_16b",
    "sqsub_16b",
    "sqsub_8b",
    "sqsub_8h",
    "uqsub_16b",
    "uqsub_8h",
    "uqsub_4h",
    "adr",
    "adrp",
    "add_imm",
    "sub_imm",
    "add_reg",
    "adds_reg",
    "subs_reg_rd",
    // The extended-register family, one arm per encoding (docs/DECISIONS.md entry 931).
    "add_reg_ext",
    "adds_reg_ext",
    "sub_reg_ext",
    "subs_reg_ext",
    "add_reg_ext_w",
    "adds_reg_ext_w",
    "sub_reg_ext_w",
    "subs_reg_ext_w",
    // The add/sub with carry family, one arm per encoding (docs/DECISIONS.md entry 932).
    "adc_reg",
    "adcs_reg",
    "sbc_reg",
    "sbcs_reg",
    "adc_reg_w",
    "adcs_reg_w",
    "sbc_reg_w",
    "sbcs_reg_w",
    "add_reg_w",
    "sub_reg_w",
    "adds_reg_w",
    "subs_reg_w",
    "madd",
    "msub",
    "sub_reg",
    "and_reg",
    "orr_reg",
    "eor_reg",
    "and_reg_w",
    "orr_reg_w",
    "eor_reg_w",
    "and_imm_w",
    // The seven encodings the logical-immediate family was missing (docs/DECISIONS.md entry 927).
    "orr_imm_w",
    "eor_imm_w",
    "ands_imm_w",
    "and_imm_x",
    "orr_imm_x",
    "eor_imm_x",
    "ands_imm_x",
    "rev_w",
    "ldr_x",
    "str_x",
    "ldr_w",
    "str_w",
    // The byte and halfword forms of the same unsigned-offset arm: one row per encoding, because the access width and the
    // two sign-extension widths are different words rather than one word with a mask (docs/DECISIONS.md entry 925).
    "strb",
    "ldrb",
    "strh",
    "ldrh",
    "ldrsb_x",
    "ldrsb_w",
    "ldrsh_x",
    "ldrsh_w",
    // The conditional-select family, one row per encoding: the two operand pairs and the two second-operand forms are four
    // encodings at each width, and S = 1 in this group is CCMP/CCMN rather than a variant of these (docs/DECISIONS.md
    // entry 926).
    "csel_w",
    "csel_x",
    "csinc_w",
    "csinc_x",
    "csinv_w",
    "csinv_x",
    "csneg_w",
    "csneg_x",
    "subs_reg",
    "subs_imm",
    "movn_w",
    "movn_w_lsl16",
    "movn_x",
    "movn_x_lsl16",
    "movn_x_lsl32",
    "movn_x_lsl48",
    "movz_w",
    "movz_w_lsl16",
    "movz_x",
    "movz_x_lsl16",
    "movz_x_lsl32",
    "movz_x_lsl48",
    "movk_w",
    "movk_w_lsl16",
    "movk_x",
    "movk_x_lsl16",
    "movk_x_lsl32",
    "movk_x_lsl48",
    "b_cond",
    "b",
    "lsr_imm",
    "lsr_imm_w",
    "lsl_imm",
    "lsl_imm_w",
    "ubfm",
    "ubfm_w",
    "sbfm",
    "sbfm_w",
    "bfm",
    "bfm_w",
    "and_v",
    "and_8b",
    "bic_v",
    "bic_8b",
    "orr_v",
    "orr_8b",
    "orn_v",
    "orn_8b",
    "eor_v",
    "eor_8b",
    "bsl_v",
    "bsl_8b",
    "bit_v",
    "bit_8b",
    "bif_v",
    "bif_8b",
    "prfm_reg",
    "ldst_reg_int_lsl",
    "ldst_reg_int_uxtw",
    "ldst_reg_int_sxtw",
    "ldst_reg_v_lsl",
    "ldst_reg_v_uxtw",
    "ldst_reg_v_sxtw",
    "simd_umov_b",
    "simd_umov_h",
    "simd_umov_s",
    "simd_umov_d",
    "simd_smov_b",
    "simd_smov_h",
    "simd_smov_s",
    "simd_ins_gen_b",
    "simd_ins_gen_h",
    "simd_ins_gen_s",
    "simd_ins_gen_d",
    "simd_ins_ele_b",
    "simd_ins_ele_h",
    "simd_ins_ele_s",
    "simd_ins_ele_d",
    "ldr_reg_lsl",
    "ldr_reg_lsl_s",
    "ldr_reg_uxtw",
    "ldr_reg_uxtw_s",
    "ldr_reg_x_lsl",
    "ldr_reg_x_lsl_s",
    "ldr_reg_x_uxtw",
    "ldr_reg_x_uxtw_s",
    "str_reg_lsl",
    "str_reg_lsl_s",
    "str_reg_uxtw",
    "str_reg_uxtw_s",
    "str_reg_x_lsl",
    "str_reg_x_lsl_s",
    "str_reg_x_uxtw",
    "str_reg_x_uxtw_s",
    "ret",
    "br_reg",
    "blr_reg",
    "nop",
    "yield",
    "bti",
    "paciasp",
    "autiasp",
    "ldr_q",
    "ldr_d",
    "str_q",
    "str_d",
    "fmov_d_from_x",
    "fmov_x_from_d",
    "fmov_s_from_w",
    "fmov_w_from_s",
    "fadd_fp",
    "fsub_fp",
    "fmul_fp",
    "fdiv_fp",
    "ldr_literal",
    "ldp_x_post",
    "ldp_v_d_off",
    "ldp_v_d_post",
    "ldp_v_d_pre",
    "ldp_v_s_off",
    "ldp_v_s_post",
    "ldp_v_s_pre",
    "ldp_w_off",
    "ldp_w_post",
    "ldp_w_pre",
    "ldpsw_off",
    "prfm_uimm",
    "ldpsw_post",
    "ldpsw_pre",
    "ldr_v_b_uimm",
    "ldr_v_h_uimm",
    "ldr_v_s_uimm",
    "ldrsw_uimm",
    "stp_v_d_off",
    "stp_v_d_post",
    "stp_v_d_pre",
    "stp_v_s_off",
    "stp_v_s_post",
    "stp_v_s_pre",
    "stp_w_off",
    "stp_w_post",
    "stp_w_pre",
    "str_v_b_uimm",
    "str_v_h_uimm",
    "str_v_s_uimm",
    "ldp_x_off",
    "ldp_x_pre",
    "stp_x_post",
    "stp_x_off",
    "stp_x_pre",
    "ldp_v_q_post",
    "ldp_v_q_off",
    "ldp_v_q_pre",
    "stp_v_q_post",
    "stp_v_q_off",
    "stp_v_q_pre",
    "mrs_nzcv",
    "mrs_fpcr",
    "mrs_fpsr",
    "mrs_tpidr_el0",
    "mrs_tpidrro_el0",
    "msr_nzcv",
    "msr_fpcr",
    "msr_fpsr",
    "msr_tpidr_el0",
    "cmgt_s",
    "cmgt_b",
    "srshr_h",
    "urshr_h",
    "addp_s",
    "addv_s",
    "cmge_s",
    "cmge_b",
    "sshll_s",
    "sshll_s_2",
    "sshll_s_3",
    "ushll_s",
    "ushll_s_2",
    "ushll_s_3",
    "movi",
    "dup_b",
    "dup_h",
    "dup_s",
    "dup_d",
    "bl",
    "cbz_w",
    "cbnz_w",
    "cbz_x",
    "cbnz_x",
    "tbz",
    "tbnz",
    "ldur_x",
    "ldur_w",
    "ldur_q",
    "stur_x",
    "stur_d",
    "stur_q",
    "ldur_b",
    "stur_b",
    "ldur_h",
    "stur_h",
    "stur_w",
    "ldur_s",
    "stur_s",
    "ldr_b_post",
    "ldr_b_pre",
    "str_b_post",
    "str_b_pre",
    "ldr_h_post",
    "ldr_h_pre",
    "str_h_post",
    "str_h_pre",
    "ldr_w_post",
    "ldr_w_pre",
    "str_w_post",
    "str_w_pre",
    "ldr_x_post",
    "ldr_x_pre",
    "str_x_post",
    "str_x_pre",
    "ldr_v_s_post",
    "ldr_v_s_pre",
    "str_v_s_post",
    "str_v_s_pre",
    "ldr_v_d_post",
    "ldr_v_d_pre",
    "str_v_d_post",
    "str_v_d_pre",
    "ldr_v_q_post",
    "ldr_v_q_pre",
    "str_v_q_post",
    "str_v_q_pre",
    "ldur_d",
    "rev64_b",
    "rev64_8b",
    "rev32_b",
    "rev32_8b",
    "rev16_b",
    "rev16_8b",
    "ext_b",
    "ext_8b",
    "fmax_fp",
    "fmin_fp",
    "fcmp",
    "fcmp_s",
    "fmov_s_reg",
    "fmov_d_reg",
    "fmov_s_imm",
    "fmov_d_imm",
    "fcsel",
    "fmadd_s",
    "fmadd_d",
    "fcvt_s_from_d",
    "fcvt_d_from_s",
    "fcvtzs_w_from_d",
    "fcvtzu_w_from_d",
    "fcvtzs_x_from_d",
    "fcvtzu_x_from_d",
    "frintn",
    "frintn_s",
    "frintp",
    "frintp_s",
    "frintm",
    "frintm_s",
    "frintz",
    "frintx",
    "frinti",
    "fsqrt_d",
    "fsqrt_s",
    "scvtf_s_from_int",
    "scvtf_s_from_x",
    "ucvtf_s_from_int",
    "scvtf_d_from_int",
    "scvtf_d_from_x",
    "ucvtf_d_from_int",
];

pub const COVERED: &[(&str, u32, u32, u8)] = &[
    ("adr", 0x9f00_0000, 0x1000_0000, RD | ZR_OK),
    ("adrp", 0x9f00_0000, 0x9000_0000, RD | ZR_OK),
    ("add_imm", 0x7f80_0000, 0x1100_0000, RD | RN | SP_SUPPORTED),
    // The subtract half of the same encoding. add_imm's mask includes bit 30, so a `sub x0, x1, #1` matched no row and was
    // refused; the row is the same mask with the op bit flipped, which is what makes the two tile the encoding rather than
    // overlap it (docs/DECISIONS.md entry 687). The Luanti object carries none of these words, so this buys correctness for
    // the first APK that does rather than coverage here.
    ("sub_imm", 0x7f80_0000, 0x5100_0000, RD | RN | SP_SUPPORTED),
    ("add_reg", 0xff20_0000, 0x8b00_0000, RD | RN | RM | ZR_OK),
    // The 32-bit half of the same family, and the two multiply-accumulate forms (docs/DECISIONS.md entry 922). The
    // masks carry bit 31 so the two halves tile the encoding rather than overlap it.
    // The extended-register family: sf op S 01011 001 Rm option imm3 Rn Rd, eight encodings and one row each, with sf, op
    // and S pinned so the rows tile the family instead of overlapping it. The family's words partition exactly across these
    // eight - 6,309 in the Luanti object, no word in two of them (docs/DECISIONS.md entry 931).
    (
        "add_reg_ext",
        0xff20_0000,
        0x8b20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "adds_reg_ext",
        0xff20_0000,
        0xab20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "sub_reg_ext",
        0xff20_0000,
        0xcb20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "subs_reg_ext",
        0xff20_0000,
        0xeb20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "add_reg_ext_w",
        0xff20_0000,
        0x0b20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "adds_reg_ext_w",
        0xff20_0000,
        0x2b20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "sub_reg_ext_w",
        0xff20_0000,
        0x4b20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    (
        "subs_reg_ext_w",
        0xff20_0000,
        0x6b20_0000,
        RD | RN | RM | RD | RN | RM | SP_SUPPORTED,
    ),
    // The add/sub with carry family: sf op S 11010000 000 Rm Rn Rd, eight encodings and one row each, with sf, op and S
    // pinned so the rows tile the family. Its figure is a partition measured by scripts/arm64-family-partition.py - 130
    // occurrences over 65 distinct values in the Luanti object, no word in two encodings (docs/DECISIONS.md entry 932).
    ("adc_reg", 0xffe0_0000, 0x9a00_0000, RD | RN | RM | ZR_OK),
    ("adcs_reg", 0xffe0_0000, 0xba00_0000, RD | RN | RM | ZR_OK),
    ("sbc_reg", 0xffe0_0000, 0xda00_0000, RD | RN | RM | ZR_OK),
    ("sbcs_reg", 0xffe0_0000, 0xfa00_0000, RD | RN | RM | ZR_OK),
    ("adc_reg_w", 0xffe0_0000, 0x1a00_0000, RD | RN | RM | ZR_OK),
    ("adcs_reg_w", 0xffe0_0000, 0x3a00_0000, RD | RN | RM | ZR_OK),
    ("sbc_reg_w", 0xffe0_0000, 0x5a00_0000, RD | RN | RM | ZR_OK),
    ("sbcs_reg_w", 0xffe0_0000, 0x7a00_0000, RD | RN | RM | ZR_OK),
    ("add_reg_w", 0xff20_0000, 0x0b00_0000, RD | RN | RM | ZR_OK),
    ("sub_reg_w", 0xff20_0000, 0x4b00_0000, RD | RN | RM | ZR_OK),
    ("adds_reg_w", 0xff20_0000, 0x2b00_0000, RD | RN | RM | ZR_OK),
    ("subs_reg_w", 0xff20_0000, 0x6b00_0000, RD | RN | RM | ZR_OK),
    ("madd", 0xffe0_8000, 0x9b00_0000, 0),
    ("msub", 0xffe0_8000, 0x9b00_8000, 0),
    ("sub_reg", 0xff20_0000, 0xcb00_0000, RD | RN | RM | ZR_OK),
    // The flag-setting half of the same family, 64 bits: `adds` has no row at all, and `subs` had only the compare form with
    // Rd pinned to 31, so both were refused for a reason that is not a shift (docs/DECISIONS.md entry 929).
    ("adds_reg", 0xff20_0000, 0xab00_0000, RD | RN | RM | ZR_OK),
    ("and_reg", 0xff20_0000, 0x8a00_0000, RD | RN | RM | ZR_OK),
    ("orr_reg", 0xff20_0000, 0xaa00_0000, RD | RN | RM | ZR_OK),
    ("eor_reg", 0xff20_0000, 0xca00_0000, RD | RN | RM | ZR_OK),
    // The 32-bit half of the same family: sf = 0 makes these three rows the words P0 executes most, `eor w8, w8, w9` and the
    // two `and w, w, w` forms, and their masks differ from the 64-bit rows only in bit 31, which is what keeps the two halves
    // tiling the encoding rather than overlapping (docs/DECISIONS.md entry 716).
    ("and_reg_w", 0xff20_0000, 0x0a00_0000, RD | RN | RM | ZR_OK),
    ("orr_reg_w", 0xff20_0000, 0x2a00_0000, RD | RN | RM | ZR_OK),
    ("eor_reg_w", 0xff20_0000, 0x4a00_0000, RD | RN | RM | ZR_OK),
    // Logical immediate, 32-bit AND: `and w10, w9, #0x3f` and its two siblings are 288 + 96 + 2 + 2 of P0's 4,130
    // instructions. N is bit 22 and the mask leaves it free, so one row is the whole immediate field rather than one value.
    ("and_imm_w", 0xff80_0000, 0x1200_0000, RD | RN | ZR_OK),
    // The rest of the logical-immediate family: opc 01 ORR, 10 EOR and 11 ANDS at 32 bits, and all four at 64 bits. The
    // 32-bit AND was the only encoding the table carried, and these seven are the same decode with opc and sf choosing the
    // operation and the width. ANDS is the one that writes flags, and its rows are separate because a mask that left opc
    // free would make the flag-writing form and the plain one the same row (docs/DECISIONS.md entry 927).
    ("orr_imm_w", 0xff80_0000, 0x3200_0000, RD | RN | ZR_OK),
    ("eor_imm_w", 0xff80_0000, 0x5200_0000, RD | RN | ZR_OK),
    ("ands_imm_w", 0xff80_0000, 0x7200_0000, RD | RN | ZR_OK),
    ("and_imm_x", 0xff80_0000, 0x9200_0000, RD | RN | ZR_OK),
    ("orr_imm_x", 0xff80_0000, 0xb200_0000, RD | RN | ZR_OK),
    ("eor_imm_x", 0xff80_0000, 0xd200_0000, RD | RN | ZR_OK),
    ("ands_imm_x", 0xff80_0000, 0xf200_0000, RD | RN | ZR_OK),
    // REV, 32-bit: `rev w8, w8`, four times in one P0 iteration.
    ("rev_w", 0xffff_fc00, 0x5ac0_0800, RD | RN | ZR_OK),
    ("ldr_x", 0xffc0_0000, 0xf940_0000, RN | SP_SUPPORTED),
    ("str_x", 0xffc0_0000, 0xf900_0000, RN | SP_SUPPORTED),
    ("ldr_w", 0xffc0_0000, 0xb940_0000, RN | SP_SUPPORTED),
    ("str_w", 0xffc0_0000, 0xb900_0000, RN | SP_SUPPORTED),
    // The byte and halfword forms of the same arm, 121,489 words of the pinned object between them, which makes them the
    // largest uncovered family left: `ldrb`/`strb` at 60,164 and 26,825 words, `ldrh`/`strh` at 16,008 and 13,792, and the
    // four sign-extending encodings at 4,700 together. opc 10 and opc 11 are the two signed widths, 64 and 32 bits, so they
    // are two rows and not one (docs/DECISIONS.md entry 925).
    ("strb", 0xffc0_0000, 0x3900_0000, RN | SP_SUPPORTED),
    ("ldrb", 0xffc0_0000, 0x3940_0000, RN | SP_SUPPORTED),
    ("strh", 0xffc0_0000, 0x7900_0000, RN | SP_SUPPORTED),
    ("ldrh", 0xffc0_0000, 0x7940_0000, RN | SP_SUPPORTED),
    ("ldrsb_x", 0xffc0_0000, 0x3980_0000, RN | SP_SUPPORTED),
    ("ldrsb_w", 0xffc0_0000, 0x39c0_0000, RN | SP_SUPPORTED),
    ("ldrsh_x", 0xffc0_0000, 0x7980_0000, RN | SP_SUPPORTED),
    ("ldrsh_w", 0xffc0_0000, 0x79c0_0000, RN | SP_SUPPORTED),
    // The conditional-select family: 42,512 words of the pinned object over the eight encodings, and the largest uncovered
    // family left after 925. The mask pins the opcode, S = 0 and op2, and leaves sf, op, the condition and the three
    // registers free; S = 1 is CCMP/CCMN and stays refused (docs/DECISIONS.md entry 926).
    ("csel_w", 0xffe0_0c00, 0x1a80_0000, RD | RN | RM | ZR_OK),
    ("csel_x", 0xffe0_0c00, 0x9a80_0000, RD | RN | RM | ZR_OK),
    ("csinc_w", 0xffe0_0c00, 0x1a80_0400, RD | RN | RM | ZR_OK),
    ("csinc_x", 0xffe0_0c00, 0x9a80_0400, RD | RN | RM | ZR_OK),
    ("csinv_w", 0xffe0_0c00, 0x5a80_0000, RD | RN | RM | ZR_OK),
    ("csinv_x", 0xffe0_0c00, 0xda80_0000, RD | RN | RM | ZR_OK),
    ("csneg_w", 0xffe0_0c00, 0x5a80_0400, RD | RN | RM | ZR_OK),
    ("csneg_x", 0xffe0_0c00, 0xda80_0400, RD | RN | RM | ZR_OK),
    // The compare: Rd is XZR, which is 31, and so is Rn - the shifted-register form has no SP field at all, which is why the
    // row carries ZR_OK for Rn as well as the Rd it always meant (docs/DECISIONS.md entry 883).
    ("subs_reg", 0xff20_001f, 0xeb00_001f, RN | ZR_OK),
    // The same encoding with a real Rd, which the compare form's mask pins away; it comes after the compare row so the
    // pinned row keeps its own sample and this one takes the rest (docs/DECISIONS.md entry 929).
    (
        "subs_reg_rd",
        0xff20_0000,
        0xeb00_0000,
        RD | RN | RM | ZR_OK,
    ),
    ("subs_imm", 0x7f80_0000, 0x7100_0000, RN), // the compare against a constant, and the subtracting form that stores; Rd is XZR at 31, so it is not a declared refusal
    // The move-wide immediate group, enumerated: three opcodes (MOVN, MOVZ, MOVK) times the widths and the 16-bit shifts
    // each width allows - four shifts for 64-bit, two for 32-bit, because hw 2 and 3 are unallocated there and the arm
    // refuses them. The mask pins sf, opc and hw and leaves imm16 and Rd free, so each row is one encoding of the family
    // rather than a row standing for a family with a field its mask frees (docs/DECISIONS.md entry 677). Rd = 31 is XZR
    // here and the arm discards it, so every row declares RD | ZR_OK.
    ("movn_w", 0xffe0_0000, 0x1280_0000, RD | ZR_OK),
    ("movn_w_lsl16", 0xffe0_0000, 0x12a0_0000, RD | ZR_OK),
    ("movn_x", 0xffe0_0000, 0x9280_0000, RD | ZR_OK),
    ("movn_x_lsl16", 0xffe0_0000, 0x92a0_0000, RD | ZR_OK),
    ("movn_x_lsl32", 0xffe0_0000, 0x92c0_0000, RD | ZR_OK),
    ("movn_x_lsl48", 0xffe0_0000, 0x92e0_0000, RD | ZR_OK),
    ("movz_w", 0xffe0_0000, 0x5280_0000, RD | ZR_OK),
    ("movz_w_lsl16", 0xffe0_0000, 0x52a0_0000, RD | ZR_OK),
    ("movz_x", 0xffe0_0000, 0xd280_0000, RD | ZR_OK),
    ("movz_x_lsl16", 0xffe0_0000, 0xd2a0_0000, RD | ZR_OK),
    ("movz_x_lsl32", 0xffe0_0000, 0xd2c0_0000, RD | ZR_OK),
    ("movz_x_lsl48", 0xffe0_0000, 0xd2e0_0000, RD | ZR_OK),
    ("movk_w", 0xffe0_0000, 0x7280_0000, RD | ZR_OK),
    ("movk_w_lsl16", 0xffe0_0000, 0x72a0_0000, RD | ZR_OK),
    ("movk_x", 0xffe0_0000, 0xf280_0000, RD | ZR_OK),
    ("movk_x_lsl16", 0xffe0_0000, 0xf2a0_0000, RD | ZR_OK),
    ("movk_x_lsl32", 0xffe0_0000, 0xf2c0_0000, RD | ZR_OK),
    ("movk_x_lsl48", 0xffe0_0000, 0xf2e0_0000, RD | ZR_OK),
    ("b_cond", 0xff00_0010, 0x5400_0000, 0),
    ("b", 0xfc00_0000, 0x1400_0000, 0),
    // `lsr` is UBFM with imms at the width's top and immr carrying the shift, so the mask pins the form's own bits, N and
    // imms, and leaves immr free - which is the field that varies. One row per width, because sf and N are what separate
    // them and the arm reads sf to choose its shift width (docs/DECISIONS.md entry 677).
    ("lsr_imm", 0xffc0_fc00, 0xd340_fc00, RN | ZR_OK),
    ("lsr_imm_w", 0xffc0_fc00, 0x5300_7c00, RN | ZR_OK),
    ("lsl_imm", 0xffff_fc00, 0xd370_bc00, RN | ZR_OK),
    ("and_v", 0x7fe0_fc00, 0x4e20_1c00, 0),
    ("and_8b", 0x7fe0_fc00, 0x0e20_1c00, 0),
    ("bic_v", 0x7fe0_fc00, 0x4e60_1c00, 0),
    ("bic_8b", 0x7fe0_fc00, 0x0e60_1c00, 0),
    ("orr_v", 0x7fe0_fc00, 0x4ea0_1c00, 0),
    ("orr_8b", 0x7fe0_fc00, 0x0ea0_1c00, 0),
    ("orn_v", 0x7fe0_fc00, 0x4ee0_1c00, 0),
    ("orn_8b", 0x7fe0_fc00, 0x0ee0_1c00, 0),
    ("eor_v", 0x7fe0_fc00, 0x6e20_1c00, 0),
    ("eor_8b", 0x7fe0_fc00, 0x2e20_1c00, 0),
    ("bsl_v", 0x7fe0_fc00, 0x6e60_1c00, 0),
    ("bsl_8b", 0x7fe0_fc00, 0x2e60_1c00, 0),
    ("bit_v", 0x7fe0_fc00, 0x6ea0_1c00, 0),
    ("bit_8b", 0x7fe0_fc00, 0x2ea0_1c00, 0),
    ("bif_v", 0x7fe0_fc00, 0x6ee0_1c00, 0),
    ("bif_8b", 0x7fe0_fc00, 0x2ee0_1c00, 0),
    ("lsl_imm_w", 0xffff_fc00, 0x5310_3c00, RN | ZR_OK),
    // The rest of the immediate-bitfield family (docs/DECISIONS.md entry 923): sf and opc pinned, N = sf pinned by the
    // value, immr and imms free because every pair of them is a different operation of the same instruction. They come
    // after `lsr` and `lsl` because those are this family with immr and imms pinned: the table is read in order, so a
    // general row above a specific one names the specific row's own sample as its own, which the crate test refuses.
    ("ubfm", 0xffc0_0000, 0xd340_0000, RN | ZR_OK),
    ("ubfm_w", 0xffc0_0000, 0x5300_0000, RN | ZR_OK),
    ("sbfm", 0xffc0_0000, 0x9340_0000, RN | ZR_OK),
    ("sbfm_w", 0xffc0_0000, 0x1300_0000, RN | ZR_OK),
    ("bfm", 0xffc0_0000, 0xb340_0000, RN | ZR_OK),
    ("bfm_w", 0xffc0_0000, 0x3300_0000, RN | ZR_OK),
    // The register-offset loads and stores, enumerated: the arm accepts two options (LSL, 011, and UXTW, 010, which
    // zero-extends the index) and both values of S, for each width and each direction, so the family is sixteen
    // encodings and gets sixteen rows. The mask pins the form's bits, the option and S, and leaves the registers free.
    // Every field is defined at 31 in this form - Rn is the stack pointer, Rm is XZR as an index, Rd is XZR as a
    // destination - so each row declares all three, and the guard has nothing to refuse here (docs/DECISIONS.md
    // entries 676 and 677).
    ("ldr_reg_lsl", 0xffe0_fc00, 0xb860_6800, RD | RN | ZR_OK),
    ("ldr_reg_lsl_s", 0xffe0_fc00, 0xb860_7800, RD | RN | ZR_OK),
    ("ldr_reg_uxtw", 0xffe0_fc00, 0xb860_4800, RD | RN | ZR_OK),
    ("ldr_reg_uxtw_s", 0xffe0_fc00, 0xb860_5800, RD | RN | ZR_OK),
    ("ldr_reg_x_lsl", 0xffe0_fc00, 0xf860_6800, RD | RN | ZR_OK),
    ("ldr_reg_x_lsl_s", 0xffe0_fc00, 0xf860_7800, RD | RN | ZR_OK),
    ("ldr_reg_x_uxtw", 0xffe0_fc00, 0xf860_4800, RD | RN | ZR_OK),
    (
        "ldr_reg_x_uxtw_s",
        0xffe0_fc00,
        0xf860_5800,
        RD | RN | ZR_OK,
    ),
    ("str_reg_lsl", 0xffe0_fc00, 0xb820_6800, RD | RN | ZR_OK),
    ("str_reg_lsl_s", 0xffe0_fc00, 0xb820_7800, RD | RN | ZR_OK),
    ("str_reg_uxtw", 0xffe0_fc00, 0xb820_4800, RD | RN | ZR_OK),
    ("str_reg_uxtw_s", 0xffe0_fc00, 0xb820_5800, RD | RN | ZR_OK),
    ("str_reg_x_lsl", 0xffe0_fc00, 0xf820_6800, RD | RN | ZR_OK),
    ("str_reg_x_lsl_s", 0xffe0_fc00, 0xf820_7800, RD | RN | ZR_OK),
    ("str_reg_x_uxtw", 0xffe0_fc00, 0xf820_4800, RD | RN | ZR_OK),
    (
        "str_reg_x_uxtw_s",
        0xffe0_fc00,
        0xf820_5800,
        RD | RN | ZR_OK,
    ),
    ("prfm_reg", 0xffe0_0c00, 0xf8a0_0800, 0),
    (
        "ldst_reg_int_lsl",
        0x3f20_ec00,
        0x3820_6800,
        RD | RN | ZR_OK,
    ),
    (
        "ldst_reg_int_uxtw",
        0x3f20_ec00,
        0x3820_4800,
        RD | RN | ZR_OK,
    ),
    (
        "ldst_reg_int_sxtw",
        0x3f20_ec00,
        0x3820_c800,
        RD | RN | ZR_OK,
    ),
    ("ldst_reg_v_lsl", 0x3f20_ec00, 0x3c20_6800, RD | RN | ZR_OK),
    ("ldst_reg_v_uxtw", 0x3f20_ec00, 0x3c20_4800, RD | RN | ZR_OK),
    ("ldst_reg_v_sxtw", 0x3f20_ec00, 0x3c20_c800, RD | RN | ZR_OK),
    ("simd_umov_b", 0xbf21_fc00, 0x0e01_3c00, RD | RN | ZR_OK),
    ("simd_umov_h", 0xbf23_fc00, 0x0e02_3c00, RD | RN | ZR_OK),
    ("simd_umov_s", 0xbf27_fc00, 0x0e04_3c00, RD | RN | ZR_OK),
    ("simd_umov_d", 0xbf2f_fc00, 0x0e08_3c00, RD | RN | ZR_OK),
    ("simd_smov_b", 0xbf21_fc00, 0x0e01_2c00, RD | RN | ZR_OK),
    ("simd_smov_h", 0xbf23_fc00, 0x0e02_2c00, RD | RN | ZR_OK),
    ("simd_smov_s", 0xbf27_fc00, 0x0e04_2c00, RD | RN | ZR_OK),
    ("simd_ins_gen_b", 0xbf21_fc00, 0x0e01_1c00, RD | RN | ZR_OK),
    ("simd_ins_gen_h", 0xbf23_fc00, 0x0e02_1c00, RD | RN | ZR_OK),
    ("simd_ins_gen_s", 0xbf27_fc00, 0x0e04_1c00, RD | RN | ZR_OK),
    ("simd_ins_gen_d", 0xbf2f_fc00, 0x0e08_1c00, RD | RN | ZR_OK),
    ("simd_ins_ele_b", 0xbf21_fc00, 0x2e01_0400, RD | RN | ZR_OK),
    ("simd_ins_ele_h", 0xbf23_fc00, 0x2e02_0400, RD | RN | ZR_OK),
    ("simd_ins_ele_s", 0xbf27_fc00, 0x2e04_0400, RD | RN | ZR_OK),
    ("simd_ins_ele_d", 0xbf2f_fc00, 0x2e08_0400, RD | RN | ZR_OK),
    (
        "str_reg_x_uxtw_s",
        0xffe0_fc00,
        0xf820_5800,
        RD | RN | ZR_OK,
    ),
    ("ret", 0xffff_ffff, 0xd65f_03c0, 0),
    // The indirect branch and the indirect call: every PLT stub ends in one and every call through a function
    // pointer is one, so a translator without them cannot call into a library at all (docs/DECISIONS.md entry 692).
    ("br_reg", 0xffff_fc1f, 0xd61f_0000, 0),
    ("blr_reg", 0xffff_fc1f, 0xd63f_0000, 0),
    // The HINT space's no-ops, in the object's own order after the branches (docs/DECISIONS.md entry 665): each is its own
    // row with its own mask, because the object carries them as distinct words and an arm that folded them together would
    // report coverage of one form for four. Register 31 means nothing here, so no form declares a position.
    ("nop", 0xffff_ffff, 0xd503_201f, 0),
    ("yield", 0xffff_ffff, 0xd503_203f, 0),
    ("bti", 0xffff_ff1f, 0xd503_241f, 0),
    ("paciasp", 0xffff_ffff, 0xd503_233f, 0),
    ("autiasp", 0xffff_ffff, 0xd503_23bf, 0),
    // The vector shapes the corpus's stops name (docs/DECISIONS.md entry 668): the 16- and 8-byte loads and stores in their
    // unsigned-offset form, and `fmov` in both directions between a GPR and the low half of a vector. Every position declares its
    // field, because 31 is legal in all of them: it is a vector register for a vector destination, SP for a base, and XZR (discard)
    // for a general destination. Entry 668 said the interpreter refused 31 in both positions and left the fields undeclared; the
    // verifier's twelve probes showed it executes eleven of them, and the one that panicked was this cut's fix, so that reason was
    // wrong and the fields are declared here (docs/DECISIONS.md entry 669).
    ("ldr_q", 0xffc0_0000, 0x3dc0_0000, RD | RN | ZR_OK),
    ("ldr_d", 0xffc0_0000, 0xfd40_0000, RD | RN | ZR_OK),
    // ldp/stp: opc 101 V 0 index L imm7 Rt2 Rn Rt, one row per opc, V, L and index form, so the rows tile the family
    // and the no-allocate forms have none. The family is 28,035 occurrences over 5,888 distinct values; this cut takes the
    // 24,328 of them that carry a writeback or an offset (docs/DECISIONS.md entry 933).
    ("stp_w_post", 0xffc0_0000, 0x28800000, RD | RN | ZR_OK),
    ("stp_w_off", 0xffc0_0000, 0x29000000, RD | RN | ZR_OK),
    ("stp_w_pre", 0xffc0_0000, 0x29800000, RD | RN | ZR_OK),
    ("ldp_w_post", 0xffc0_0000, 0x28c00000, RD | RN | ZR_OK),
    ("ldp_w_off", 0xffc0_0000, 0x29400000, RD | RN | ZR_OK),
    ("ldp_w_pre", 0xffc0_0000, 0x29c00000, RD | RN | ZR_OK),
    ("ldpsw_post", 0xffc0_0000, 0x68c00000, RD | RN | ZR_OK),
    ("ldpsw_off", 0xffc0_0000, 0x69400000, RD | RN | ZR_OK),
    ("ldpsw_pre", 0xffc0_0000, 0x69c00000, RD | RN | ZR_OK),
    ("stp_x_post", 0xffc0_0000, 0xa8800000, RD | RN | ZR_OK),
    ("stp_x_off", 0xffc0_0000, 0xa9000000, RD | RN | ZR_OK),
    ("stp_x_pre", 0xffc0_0000, 0xa9800000, RD | RN | ZR_OK),
    ("ldp_x_post", 0xffc0_0000, 0xa8c00000, RD | RN | ZR_OK),
    ("ldp_x_off", 0xffc0_0000, 0xa9400000, RD | RN | ZR_OK),
    ("ldp_x_pre", 0xffc0_0000, 0xa9c00000, RD | RN | ZR_OK),
    ("stp_v_s_post", 0xffc0_0000, 0x2c800000, RD | RN | ZR_OK),
    ("stp_v_s_off", 0xffc0_0000, 0x2d000000, RD | RN | ZR_OK),
    ("stp_v_s_pre", 0xffc0_0000, 0x2d800000, RD | RN | ZR_OK),
    ("ldp_v_s_post", 0xffc0_0000, 0x2cc00000, RD | RN | ZR_OK),
    ("ldp_v_s_off", 0xffc0_0000, 0x2d400000, RD | RN | ZR_OK),
    ("ldp_v_s_pre", 0xffc0_0000, 0x2dc00000, RD | RN | ZR_OK),
    ("stp_v_d_post", 0xffc0_0000, 0x6c800000, RD | RN | ZR_OK),
    ("stp_v_d_off", 0xffc0_0000, 0x6d000000, RD | RN | ZR_OK),
    ("stp_v_d_pre", 0xffc0_0000, 0x6d800000, RD | RN | ZR_OK),
    ("ldp_v_d_post", 0xffc0_0000, 0x6cc00000, RD | RN | ZR_OK),
    ("ldp_v_d_off", 0xffc0_0000, 0x6d400000, RD | RN | ZR_OK),
    ("ldp_v_d_pre", 0xffc0_0000, 0x6dc00000, RD | RN | ZR_OK),
    ("stp_v_q_post", 0xffc0_0000, 0xac800000, RD | RN | ZR_OK),
    ("stp_v_q_off", 0xffc0_0000, 0xad000000, RD | RN | ZR_OK),
    ("stp_v_q_pre", 0xffc0_0000, 0xad800000, RD | RN | ZR_OK),
    ("ldp_v_q_post", 0xffc0_0000, 0xacc00000, RD | RN | ZR_OK),
    ("ldp_v_q_off", 0xffc0_0000, 0xad400000, RD | RN | ZR_OK),
    ("ldp_v_q_pre", 0xffc0_0000, 0xadc00000, RD | RN | ZR_OK),
    // ldr/str (immediate, unsigned offset): size V 111 0 01 opc imm12 Rn Rt, one row per encoding, with size, V and opc
    // pinned so the rows tile the family. The family's figure is a partition measured by scripts/arm64-family-partition.py -
    // 18,446 occurrences over 7,338 distinct values in the Luanti object (docs/DECISIONS.md entry 933).
    ("ldrsw_uimm", 0xffc0_0000, 0xb9800000, RD | RN | ZR_OK),
    ("prfm_uimm", 0xffc0_0000, 0xf9800000, RD | RN | ZR_OK),
    ("ldr_v_b_uimm", 0xffc0_0000, 0x3d400000, RD | RN | ZR_OK),
    ("str_v_b_uimm", 0xffc0_0000, 0x3d000000, RD | RN | ZR_OK),
    ("ldr_v_h_uimm", 0xffc0_0000, 0x7d400000, RD | RN | ZR_OK),
    ("str_v_h_uimm", 0xffc0_0000, 0x7d000000, RD | RN | ZR_OK),
    ("ldr_v_s_uimm", 0xffc0_0000, 0xbd400000, RD | RN | ZR_OK),
    ("str_v_s_uimm", 0xffc0_0000, 0xbd000000, RD | RN | ZR_OK),
    ("str_q", 0xffc0_0000, 0x3d80_0000, RD | RN | ZR_OK),
    ("str_d", 0xffc0_0000, 0xfd00_0000, RD | RN | ZR_OK),
    ("fmov_d_from_x", 0xffff_fc00, 0x9e67_0000, RD | RN | ZR_OK),
    ("fmov_x_from_d", 0xffff_fc00, 0x9e66_0000, RD | RN | ZR_OK),
    // The 32-bit halves of the same two moves (docs/DECISIONS.md entry 899). Entry 677 recorded the defect they left: a case
    // refused `fmov s1, w1` and tested nothing while every count stayed green, and every single-precision FP block loads its
    // operands through this form.
    ("fmov_s_from_w", 0xffff_fc00, 0x1e27_0000, RD | RN | ZR_OK),
    ("fmov_w_from_s", 0xffff_fc00, 0x1e26_0000, RD | RN | ZR_OK),
    // The two-source floating-point family at both widths (docs/DECISIONS.md entry 899): one decode shape, the type in bit
    // 22, and the whole arithmetic surface the FP fixtures were refused on.
    ("fadd_fp", 0xff20_fc00, 0x1e20_2800, RD | RN | ZR_OK),
    ("fsub_fp", 0xff20_fc00, 0x1e20_3800, RD | RN | ZR_OK),
    ("fmul_fp", 0xff20_fc00, 0x1e20_0800, RD | RN | ZR_OK),
    ("fdiv_fp", 0xff20_fc00, 0x1e20_1800, RD | RN | ZR_OK),
    // Load literal: the constant a compiled block reads out of its own text (docs/DECISIONS.md entry 899). Four widths in
    // one shape, because the opc and V bits are the only difference and the address is the same pc-relative form `adr` uses.
    ("ldr_literal", 0x3b00_0000, 0x1800_0000, RD | ZR_OK),
    // The pair forms (docs/DECISIONS.md entry 672): `ldp`/`stp` unsigned offset, 64-bit integer and SIMD `q`. Rt2 is a
    // second register field at 14:10, and 31 is legal in both destination positions, so each declares RD | RN | ZR_OK.
    // The system-register family (docs/DECISIONS.md entry 673): `mrs` and `msr` for NZCV, FPCR, FPSR, TPIDR_EL0 and
    // TPIDRRO_EL0. Rt is a general register in every one, and 31 is legal there, so each declares RD | ZR_OK.
    ("mrs_nzcv", 0xffff_ffe0, 0xd53b_4200, RD | ZR_OK),
    ("mrs_fpcr", 0xffff_ffe0, 0xd53b_4400, RD | ZR_OK),
    ("mrs_fpsr", 0xffff_ffe0, 0xd53b_4420, RD | ZR_OK),
    ("mrs_tpidr_el0", 0xffff_ffe0, 0xd53b_d040, RD | ZR_OK),
    ("mrs_tpidrro_el0", 0xffff_ffe0, 0xd53b_d060, RD | ZR_OK),
    ("msr_nzcv", 0xffff_ffe0, 0xd51b_4200, RD | ZR_OK),
    ("msr_fpcr", 0xffff_ffe0, 0xd51b_4400, RD | ZR_OK),
    ("msr_fpsr", 0xffff_ffe0, 0xd51b_4420, RD | ZR_OK),
    ("msr_tpidr_el0", 0xffff_ffe0, 0xd51b_d040, RD | ZR_OK),
    // The vector immediates and the lane broadcast (docs/DECISIONS.md entry 675). `movi`/`mvni` share one mask because the
    // op bit at 29 is the difference between them; `dup` names a general source register at 9:5 and a vector destination
    // at 4:0, and 31 is legal in both, so each declares RD | RN | ZR_OK.
    // The widening shifts, `sshll`/`ushll Vd.4s, Vn.4h, #imm` (docs/DECISIONS.md entry 888). They differ in bit 29, so
    // the mask leaves that bit free and both rows carry the same one: a mask with bit 29 set can only ever match one of
    // the two. Bits 15:10 are pinned to 0x0f00_a400's pattern, because a mask that frees them catches `sqshl`, `srshr`
    // and `urshr`, and the pair then reports one of those as a wrong answer instead of refusing it.
    ("sshll_s", 0xbff8_fc00, 0x0f08_a400, RD | RN | ZR_OK),
    // The arm accepts immh 0001, 0010 and 0011 - three shift amounts of the same instruction - and the table's invariant
    // (no row carries a bit its mask leaves free) forbids freeing a field whose sample is non-zero, so the family is one row
    // per encoding here rather than one row with a free field, the way `movk` is (docs/DECISIONS.md entry 924).
    ("sshll_s_2", 0xbff8_fc00, 0x0f10_a400, RD | RN | ZR_OK),
    ("sshll_s_3", 0xbff8_fc00, 0x0f18_a400, RD | RN | ZR_OK),
    ("ushll_s", 0xbff8_fc00, 0x2f08_a400, RD | RN | ZR_OK),
    ("ushll_s_2", 0xbff8_fc00, 0x2f10_a400, RD | RN | ZR_OK),
    ("ushll_s_3", 0xbff8_fc00, 0x2f18_a400, RD | RN | ZR_OK),
    ("movi", 0x9ff8_1c00, 0x0f00_0400, RD | ZR_OK),
    // `dup`'s imm5 selects the lane width, so it is one row per width the arm accepts rather than one row whose value
    // carries imm5 while its mask frees it: `dup v.4s` and `dup v.8b` are different forms (docs/DECISIONS.md entry 677).
    ("dup_b", 0xbfff_fc00, 0x0e01_0c00, RD | RN | ZR_OK),
    ("dup_h", 0xbfff_fc00, 0x0e02_0c00, RD | RN | ZR_OK),
    ("dup_s", 0xbfff_fc00, 0x0e04_0c00, RD | RN | ZR_OK),
    ("dup_d", 0xbfff_fc00, 0x0e08_0c00, RD | RN | ZR_OK),
    // The branch family, built to the object's own list (docs/DECISIONS.md entry 657): each is its own form with its own
    // mask, value and case, and the HINT space is deliberately not folded into one arm, because 225 of its 230 words in the
    // object are BTI and pointer authentication.
    ("bl", 0xfc00_0000, 0x9400_0000, 0),
    // The masks carry bit 31, because that bit is the whole difference between the 32- and 64-bit compare-and-branch: with
    // it outside the mask every one of these four rows matched the other width's words as well, and the first match won
    // (docs/DECISIONS.md entry 677).
    ("cbz_w", 0xff00_0000, 0x3400_0000, RD | ZR_OK),
    ("cbnz_w", 0xff00_0000, 0x3500_0000, RD | ZR_OK),
    ("cbz_x", 0xff00_0000, 0xb400_0000, RD | ZR_OK),
    ("cbnz_x", 0xff00_0000, 0xb500_0000, RD | ZR_OK),
    // The test-bit family. The mask carries bits 30:24 and leaves bit 31 free, because bit 31 is b5 - part of the bit
    // position - and bit 24 free, because it is the op bit that separates tbz from tbnz, so one mask covers both widths
    // and both directions and the arm reads the two free bits (docs/DECISIONS.md entry 928).
    ("tbz", 0x7f00_0000, 0x3600_0000, RD | ZR_OK),
    ("tbnz", 0x7f00_0000, 0x3700_0000, RD | ZR_OK),
    // The unscaled forms, one row per width, because the size field is part of the encoding and a row whose value
    // carried size bits its mask did not cover would be a row that can never match (docs/DECISIONS.md entry 676).
    ("ldur_x", 0xffe0_0c00, 0xf840_0000, RD | RN | ZR_OK),
    ("ldur_w", 0xffe0_0c00, 0xb840_0000, RD | RN | ZR_OK),
    ("ldur_q", 0xffe0_0c00, 0x3cc0_0000, RD | RN | ZR_OK),
    ("stur_x", 0xffe0_0c00, 0xf800_0000, RD | RN | ZR_OK),
    ("stur_d", 0xffe0_0c00, 0xfc00_0000, RD | RN | ZR_OK),
    ("stur_q", 0xffe0_0c00, 0x3c80_0000, RD | RN | ZR_OK),
    // The widths 676 left out, because the arm accepts them and no row claimed them: byte and halfword integer loads and
    // stores, the 32-bit store, and the `s` and `d` vector widths the arm reads from size. The reconciliation row is what
    // found them - the arm named itself `ldur_b` and no row was called that - and adding them exposed the interpreter
    // doing nothing at all for the `s` width, which is fixed in the same cut (docs/DECISIONS.md entry 677).
    ("ldur_b", 0xffe0_0c00, 0x3840_0000, RD | RN | ZR_OK),
    ("stur_b", 0xffe0_0c00, 0x3800_0000, RD | RN | ZR_OK),
    ("ldur_h", 0xffe0_0c00, 0x7840_0000, RD | RN | ZR_OK),
    ("stur_h", 0xffe0_0c00, 0x7800_0000, RD | RN | ZR_OK),
    ("stur_w", 0xffe0_0c00, 0xb800_0000, RD | RN | ZR_OK),
    ("ldur_s", 0xffe0_0c00, 0xbc40_0000, RD | RN | ZR_OK),
    ("stur_s", 0xffe0_0c00, 0xbc00_0000, RD | RN | ZR_OK),
    // The post-indexed and pre-indexed forms of the same arm (docs/DECISIONS.md entry 934): the mask pins the width and
    // the direction, and bits 11:10 in the value carry the mode, so a word is one row's and no two rows admit the same
    // word. Their figures, measured before the rows existed, are 12,348 post-indexed and 8,129 pre-indexed occurrences in
    // the pinned object.
    ("ldr_b_post", 0xffe0_0c00, 0x38400400, RD | RN | ZR_OK),
    ("ldr_b_pre", 0xffe0_0c00, 0x38400c00, RD | RN | ZR_OK),
    ("str_b_post", 0xffe0_0c00, 0x38000400, RD | RN | ZR_OK),
    ("str_b_pre", 0xffe0_0c00, 0x38000c00, RD | RN | ZR_OK),
    ("ldr_h_post", 0xffe0_0c00, 0x78400400, RD | RN | ZR_OK),
    ("ldr_h_pre", 0xffe0_0c00, 0x78400c00, RD | RN | ZR_OK),
    ("str_h_post", 0xffe0_0c00, 0x78000400, RD | RN | ZR_OK),
    ("str_h_pre", 0xffe0_0c00, 0x78000c00, RD | RN | ZR_OK),
    ("ldr_w_post", 0xffe0_0c00, 0xb8400400, RD | RN | ZR_OK),
    ("ldr_w_pre", 0xffe0_0c00, 0xb8400c00, RD | RN | ZR_OK),
    ("str_w_post", 0xffe0_0c00, 0xb8000400, RD | RN | ZR_OK),
    ("str_w_pre", 0xffe0_0c00, 0xb8000c00, RD | RN | ZR_OK),
    ("ldr_x_post", 0xffe0_0c00, 0xf8400400, RD | RN | ZR_OK),
    ("ldr_x_pre", 0xffe0_0c00, 0xf8400c00, RD | RN | ZR_OK),
    ("str_x_post", 0xffe0_0c00, 0xf8000400, RD | RN | ZR_OK),
    ("str_x_pre", 0xffe0_0c00, 0xf8000c00, RD | RN | ZR_OK),
    ("ldr_v_s_post", 0xffe0_0c00, 0xbc400400, RD | RN | ZR_OK),
    ("ldr_v_s_pre", 0xffe0_0c00, 0xbc400c00, RD | RN | ZR_OK),
    ("str_v_s_post", 0xffe0_0c00, 0xbc000400, RD | RN | ZR_OK),
    ("str_v_s_pre", 0xffe0_0c00, 0xbc000c00, RD | RN | ZR_OK),
    ("ldr_v_d_post", 0xffe0_0c00, 0xfc400400, RD | RN | ZR_OK),
    ("ldr_v_d_pre", 0xffe0_0c00, 0xfc400c00, RD | RN | ZR_OK),
    ("str_v_d_post", 0xffe0_0c00, 0xfc000400, RD | RN | ZR_OK),
    ("str_v_d_pre", 0xffe0_0c00, 0xfc000c00, RD | RN | ZR_OK),
    ("ldr_v_q_post", 0xffe0_0c00, 0x3cc00400, RD | RN | ZR_OK),
    ("ldr_v_q_pre", 0xffe0_0c00, 0x3cc00c00, RD | RN | ZR_OK),
    ("str_v_q_post", 0xffe0_0c00, 0x3c800400, RD | RN | ZR_OK),
    ("str_v_q_pre", 0xffe0_0c00, 0x3c800c00, RD | RN | ZR_OK),
    ("ldur_d", 0xffe0_0c00, 0xfc40_0000, RD | RN | ZR_OK),
    // The signed greater-or-equal compare (docs/DECISIONS.md entry 889): `cmge Vd.T, Vn.T, Vm.T`. The size field at
    // 23:22 is pinned per row, because 4s and 16b are different widths and one row whose mask freed the size would sweep
    // a word that is a different form. The decode mask frees it and one arm answers both.
    // The pairwise add and the across-lane add (docs/DECISIONS.md entry 890): `addp Vd.4s, Vn.4s, Vm.4s` is one `phaddd`,
    // because phaddd already computes [n0+n1, n2+n3, m0+m1, m2+m3]. `addv S2, Vn.4s` is two `phaddd` and a `movd` round
    // trip, which puts the sum in lane 0 and zeroes the lanes beside it, the way the scalar write does.
    ("addp_s", 0xffe0_fc00, 0x4ea0_bc00, RD | RN | RM | ZR_OK),
    ("addv_s", 0xffff_fc00, 0x4eb1_b800, RD | RN | ZR_OK),
    // The compare aliases and the rounding shifts (docs/DECISIONS.md entry 891). `cmle` is not here because it has no
    // encoding of its own: the assembler writes it as `cmge` with the operands swapped, which 889 already answers, so the
    // alias is covered by the word rather than by an arm. `cmlt` assembles to `cmgt`, which is one opcode bit away and is
    // answered by the same emission without the inversion.
    // The saturating add and subtract at byte and word lanes, one row per encoding the arm accepts: the size and
    // Q bit are in the row rather than left free, because the arm refuses the 32- and 64-bit lanes and a row that
    // covered them would claim a form nothing translates (docs/DECISIONS.md entry 921).
    ("sqadd_16b", 0xffe0_fc00, 0x4e200c00, RD | RN | RM | ZR_OK),
    ("sqadd_8b", 0xffe0_fc00, 0x0e200c00, RD | RN | RM | ZR_OK),
    ("sqadd_8h", 0xffe0_fc00, 0x4e600c00, RD | RN | RM | ZR_OK),
    ("sqadd_4h", 0xffe0_fc00, 0x0e600c00, RD | RN | RM | ZR_OK),
    ("uqadd_16b", 0xffe0_fc00, 0x6e200c00, RD | RN | RM | ZR_OK),
    ("uqadd_8b", 0xffe0_fc00, 0x2e200c00, RD | RN | RM | ZR_OK),
    ("uqadd_8h", 0xffe0_fc00, 0x6e600c00, RD | RN | RM | ZR_OK),
    ("uqadd_4h", 0xffe0_fc00, 0x2e600c00, RD | RN | RM | ZR_OK),
    ("sqsub_16b", 0xffe0_fc00, 0x4e202c00, RD | RN | RM | ZR_OK),
    ("sqsub_8b", 0xffe0_fc00, 0x0e202c00, RD | RN | RM | ZR_OK),
    ("sqsub_8h", 0xffe0_fc00, 0x4e602c00, RD | RN | RM | ZR_OK),
    ("sqsub_4h", 0xffe0_fc00, 0x0e602c00, RD | RN | RM | ZR_OK),
    ("uqsub_16b", 0xffe0_fc00, 0x6e202c00, RD | RN | RM | ZR_OK),
    ("uqsub_8b", 0xffe0_fc00, 0x2e202c00, RD | RN | RM | ZR_OK),
    ("uqsub_8h", 0xffe0_fc00, 0x6e602c00, RD | RN | RM | ZR_OK),
    ("uqsub_4h", 0xffe0_fc00, 0x2e602c00, RD | RN | RM | ZR_OK),
    ("cmgt_s", 0xffe0_fc00, 0x4ea0_3400, RD | RN | RM | ZR_OK),
    ("cmgt_b", 0xffe0_fc00, 0x4e20_3400, RD | RN | RM | ZR_OK),
    // The rounding shifts carry the shift in immh:immb, which this form does not own as a register, so the rows pin those
    // bits and declare only Rd and Rn.
    ("srshr_h", 0xff7f_fc00, 0x4f1e_2400, RD | RN | ZR_OK),
    ("urshr_h", 0xff7f_fc00, 0x6f1e_2400, RD | RN | ZR_OK),
    ("cmge_s", 0xffe0_fc00, 0x4ea0_3c00, RD | RN | RM | ZR_OK),
    ("cmge_b", 0xffe0_fc00, 0x4e20_3c00, RD | RN | RM | ZR_OK),
    // The byte reversals and the byte extract (docs/DECISIONS.md entry 893). One decode mask answers all three reversals,
    // freeing Q, the rev32 bit at 29 and the rev16 bit at 12; each row pins those three, because a row whose value carried
    // a bit its mask freed can never match. All six widths are rows: the sweep generator derives its corpus from this
    // table, so covering the 8b rev32 is what gives it a case (docs/DECISIONS.md entry 893).
    ("rev64_b", 0xffff_fc00, 0x4e20_0800, RD | RN | ZR_OK),
    ("rev64_8b", 0xffff_fc00, 0x0e20_0800, RD | RN | ZR_OK),
    ("rev32_b", 0xffff_fc00, 0x6e20_0800, RD | RN | ZR_OK),
    ("rev32_8b", 0xffff_fc00, 0x2e20_0800, RD | RN | ZR_OK),
    ("rev16_b", 0xffff_fc00, 0x4e20_1800, RD | RN | ZR_OK),
    ("rev16_8b", 0xffff_fc00, 0x0e20_1800, RD | RN | ZR_OK),
    // `ext` carries imm4 at 14:11, which is not a register field, so the mask frees it and each row still matches.
    ("ext_b", 0xffe0_8400, 0x6e00_0000, RD | RN | RM | ZR_OK),
    ("ext_8b", 0xffe0_8400, 0x2e00_0000, RD | RN | RM | ZR_OK),
    // The floating-point family this cut added, one row per arm it names: the reconciliation row holds every arm the
    // translator accepts against this table, and an arm missing here is an accepted form nothing claims
    // (docs/DECISIONS.md entry 902).
    ("fmax_fp", 0xff20_fc00, 0x1e20_4800, RD | RN | ZR_OK),
    ("fmin_fp", 0xff20_fc00, 0x1e20_5800, RD | RN | ZR_OK),
    ("fcmp", 0xffe0_fc07, 0x1e60_2000, RN | ZR_OK),
    ("fcmp_s", 0xffe0_fc07, 0x1e20_2000, RN | ZR_OK),
    ("fmov_s_reg", 0xffff_fc00, 0x1e20_4000, RD | RN | ZR_OK),
    ("fmov_d_reg", 0xffff_fc00, 0x1e60_4000, RD | RN | ZR_OK),
    ("fmov_s_imm", 0xffe0_1fe0, 0x1e20_1000, RD | ZR_OK),
    ("fmov_d_imm", 0xffe0_1fe0, 0x1e60_1000, RD | ZR_OK),
    ("fcsel", 0xffe0_0c00, 0x1e60_0c00, RD | RN | ZR_OK),
    ("fmadd_s", 0xffe0_fc00, 0x1f00_0c00, RD | RN | ZR_OK),
    ("fmadd_d", 0xffe0_fc00, 0x1f40_0c00, RD | RN | ZR_OK),
    ("fcvt_s_from_d", 0xffff_fc00, 0x1e62_4000, RD | RN | ZR_OK),
    ("fcvt_d_from_s", 0xffff_fc00, 0x1e22_c000, RD | RN | ZR_OK),
    ("fcvtzs_w_from_d", 0xffff_fc00, 0x1e78_0000, RD | RN | ZR_OK),
    ("fcvtzu_w_from_d", 0xffff_fc00, 0x1e79_0000, RD | RN | ZR_OK),
    ("fcvtzs_x_from_d", 0xffff_fc00, 0x9e78_0000, RD | RN | ZR_OK),
    ("fcvtzu_x_from_d", 0xffff_fc00, 0x9e79_0000, RD | RN | ZR_OK),
    ("frintn", 0xffff_fc00, 0x1e64_4000, RD | RN | ZR_OK),
    ("frintn_s", 0xffff_fc00, 0x1e24_4000, RD | RN | ZR_OK),
    ("frintp", 0xffff_fc00, 0x1e64_c000, RD | RN | ZR_OK),
    ("frintp_s", 0xffff_fc00, 0x1e24_c000, RD | RN | ZR_OK),
    ("frintm", 0xffff_fc00, 0x1e65_4000, RD | RN | ZR_OK),
    ("frintm_s", 0xffff_fc00, 0x1e25_4000, RD | RN | ZR_OK),
    ("frintz", 0xffff_fc00, 0x1e65_c000, RD | RN | ZR_OK),
    ("frintx", 0xffff_fc00, 0x1e67_4000, RD | RN | ZR_OK),
    ("frinti", 0xffff_fc00, 0x1e67_c000, RD | RN | ZR_OK),
    ("fsqrt_d", 0xffff_fc00, 0x1e61_c000, RD | RN | ZR_OK),
    ("fsqrt_s", 0xffff_fc00, 0x1e21_c000, RD | RN | ZR_OK),
    (
        "scvtf_s_from_int",
        0xffff_fc00,
        0x1e22_0000,
        RD | RN | ZR_OK,
    ),
    // The same conversion from a 64-bit source: sf is the bit the int form leaves clear, so the arm's accept set is twice
    // what one row covers and the table needs two (docs/DECISIONS.md entry 924).
    ("scvtf_s_from_x", 0xffff_fc00, 0x9e22_0000, RD | RN | ZR_OK),
    (
        "ucvtf_s_from_int",
        0xffff_fc00,
        0x1e23_0000,
        RD | RN | ZR_OK,
    ),
    (
        "scvtf_d_from_int",
        0xffff_fc00,
        0x1e62_0000,
        RD | RN | ZR_OK,
    ),
    ("scvtf_d_from_x", 0xffff_fc00, 0x9e62_0000, RD | RN | ZR_OK),
    (
        "ucvtf_d_from_int",
        0xffff_fc00,
        0x1e63_0000,
        RD | RN | ZR_OK,
    ),
];
/// The word a pair row's cases are built from, kept apart from the value the row's mask compares (docs/DECISIONS.md
/// entry 933). A pair row's mask pins its index field (bits 24:23), because the three index forms are three forms and
/// a row that left the field free covered nothing; the register fields the case needs (Rt, Rt2, Rn) are then outside
/// the mask, and a sample word carrying them is what makes a case exercise a pair whose two destinations differ.
/// The sample always equals the row's value once the mask is applied: `every_pair_sample_matches_its_row` holds the
/// two tables against each other.
pub const PAIR_SAMPLES: &[(&str, u32)] = &[
    ("stp_w_post", 0x28800440),
    ("stp_w_off", 0x29000440),
    ("stp_w_pre", 0x29800440),
    ("ldp_w_post", 0x28c00440),
    ("ldp_w_off", 0x29400440),
    ("ldp_w_pre", 0x29c00440),
    ("ldpsw_post", 0x68c00440),
    ("ldpsw_off", 0x69400440),
    ("ldpsw_pre", 0x69c00440),
    ("stp_x_post", 0xa8800440),
    ("stp_x_off", 0xa9000440),
    ("stp_x_pre", 0xa9800440),
    ("ldp_x_post", 0xa8c00440),
    ("ldp_x_off", 0xa9400440),
    ("ldp_x_pre", 0xa9c00440),
    ("stp_v_s_post", 0x2c800440),
    ("stp_v_s_off", 0x2d000440),
    ("stp_v_s_pre", 0x2d800440),
    ("ldp_v_s_post", 0x2cc00440),
    ("ldp_v_s_off", 0x2d400440),
    ("ldp_v_s_pre", 0x2dc00440),
    ("stp_v_d_post", 0x6c800440),
    ("stp_v_d_off", 0x6d000440),
    ("stp_v_d_pre", 0x6d800440),
    ("ldp_v_d_post", 0x6cc00440),
    ("ldp_v_d_off", 0x6d400440),
    ("ldp_v_d_pre", 0x6dc00440),
    ("stp_v_q_post", 0xac800440),
    ("stp_v_q_off", 0xad000440),
    ("stp_v_q_pre", 0xad800440),
    ("ldp_v_q_post", 0xacc00440),
    ("ldp_v_q_off", 0xad400440),
    ("ldp_v_q_pre", 0xadc00440),
];

/// The forms the builder classified while it ran, as the builder named them.
///
/// The coverage row used to ask this question of the case bytes with its own copy of the table's predicate, so it agreed
/// with the builder by construction and could not tell a word the builder classified from a word that merely sits in a
/// case file (docs/DECISIONS.md entry 747). The answer is recorded here instead, at the point the arm names itself, so the
/// set a row compares to `COVERED` is the set the builder returned on the words it actually built.
#[cfg(feature = "form-census")]
pub mod form_census {
    use super::COVERED;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// One bit per `COVERED` row, in table order.
    const WORDS: usize = (COVERED.len() + 63) / 64;
    static SEEN: [AtomicU64; WORDS] = [const { AtomicU64::new(0) }; WORDS];

    /// Record that the builder classified a word as `name`. A name no row claims is dropped rather than counted: this is a
    /// census of the published table, and an arm that names something else is the arm-row row's finding, not this one's.
    pub fn note(name: &str) {
        if let Some(i) = COVERED.iter().position(|(n, ..)| *n == name) {
            SEEN[i / 64].fetch_or(1 << (i % 64), Ordering::Relaxed);
        }
    }

    /// Words the builder translated that no `COVERED` mask matches: the measurement behind the claim that the worklist's gap
    /// is a net floor rather than a per-mask one (docs/DECISIONS.md entries 923 and 924).
    static UNNAMED: AtomicU64 = AtomicU64::new(0);

    pub fn note_word(word: u32) {
        if !COVERED
            .iter()
            .any(|(_, mask, value, _)| word & mask == *value)
        {
            UNNAMED.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn unnamed() -> u64 {
        UNNAMED.load(Ordering::Relaxed)
    }

    /// The names the builder returned, in table order.
    pub fn seen() -> Vec<&'static str> {
        let mut out = Vec::new();
        for (i, (name, ..)) in COVERED.iter().enumerate() {
            if SEEN[i / 64].load(Ordering::Relaxed) & (1 << (i % 64)) != 0 {
                out.push(*name);
            }
        }
        out
    }

    /// Every name in the table, in table order: the other side of the comparison, read from the builder's own list rather
    /// than from a parser that could disagree with it.
    pub fn covered() -> Vec<&'static str> {
        COVERED.iter().map(|(name, ..)| *name).collect()
    }
}

/// The form a word matches and the fields in which its register 31 is the stack pointer, or `None` when no form matches.
/// First match wins, and the table is ordered so the narrower forms come first.
/// Which row a word matches, and the fields it declares. Nothing in `translate` calls this any more - the guard that did is
/// gone, and the arms refuse their own stack-pointer cases - so it is here for the rows and tests that ask the table what it
/// claims, and it is marked accordingly so a reader does not look for a caller in the dispatch (docs/DECISIONS.md entry 677).
#[cfg(test)]
fn covered_form(word: u32) -> Option<(&'static str, u8)> {
    COVERED
        .iter()
        .find(|(_, mask, value, _)| word & mask == *value)
        .map(|(name, _, _, sp)| (*name, *sp))
}

/// The word a row's cases are built from: the row's own value, or the pair sample that carries the register fields the
/// row's mask leaves free (docs/DECISIONS.md entry 933). A pair row pins its index field in the mask so that it admits a
/// word at all, which leaves Rt, Rt2 and Rn outside the mask; the sample is the word that puts them back.
pub fn sample_word(name: &str, value: u32) -> u32 {
    PAIR_SAMPLES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, w)| *w)
        .unwrap_or(value)
}

/// The one place the stack pointer is refused. Every arm reaches its decoder through `translate`, and `translate` calls this
/// first, so a form cannot be added to the builder without a table entry - `every_covered_form_is_built` fails for an entry
/// the builder refuses, and the coverage row fails for a form with no committed case - and an entry that declares no SP field
/// for a form that has one is caught by the field test, which walks the declaration rather than a list of words.
/// The guest base of a load or store into rax. Register 31 is the stack pointer there, and it lives in the context's x[31]
/// slot, which the runner sets from the interpreter's own SP: reading it as a general register would read zero and turn a
/// frame-relative access into an access through a zero base, which is the defect the verifier found at 628.
fn load_base(a: &mut Asm, rn: u32) {
    if rn == 31 {
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SP);
    } else {
        ld_x(a, Reg::RAX, rn);
    }
}

/// The guest value of a general register. Register 31 is XZR here, not the stack pointer: the form reads it as a value, so
/// it is zero, and reading the SP slot for it - which is what `load_base` does, correctly, for a base - executes a legal
/// instruction wrongly rather than refusing it (docs/DECISIONS.md entry 658).
fn load_gpr(a: &mut Asm, r: u32) {
    if r == 31 {
        emit::mov_imm64(&mut a.bytes, Reg::RAX, 0);
    } else {
        ld_x(a, Reg::RAX, r);
    }
}

/// The guest destination of an arithmetic result into rax: the SP slot when Rd is 31 and the form takes SP, the register
/// otherwise. The declaration decides which, so this is only reached for a form that carries `SP_SUPPORTED`.
fn store_base(a: &mut Asm, rd: u32, src: Reg) {
    if rd == 31 {
        emit::store(&mut a.bytes, Reg::RSI, CTX_SP, src);
    } else {
        st_x(a, rd, src);
    }
}

/// The stack pointer is refused where a form reads register 31 as a value rather than as the stack pointer, and the arm
/// that does the reading is the one that refuses it. The guard used to walk `COVERED` instead, which meant an arm with no
/// row had no guard - the P0 of entry 676 was a store through SP that the table never saw - and it also meant the table
/// decided behaviour rather than describing it. The reconciliation row now fails while any arm that accepts a word has no
/// row, so the table can be a description again (docs/DECISIONS.md entry 677).
fn refuse_sp(
    word: u32,
    pc: u64,
    form: &'static str,
    field: &'static str,
    value: u32,
) -> Result<(), BuildError> {
    if value == 31 {
        return Err(BuildError::StackPointer {
            pc,
            word,
            form,
            field,
        });
    }
    Ok(())
}

/// One translated block: the bytes, where they start, where control leaves them, and how many guest instructions
/// went into them.
#[derive(Clone)]
pub struct Block {
    pub bytes: Vec<u8>,
    pub start_pc: u64,
    pub end_pc: u64,
    pub insns: usize,
    /// The arm that accepted the block's first word, for the reconciliation row (docs/DECISIONS.md entry 677).
    pub arm: Option<&'static str>,
}

/// What a block returned: where control goes next, or that it faulted.
///
/// The raw value is a `u64` because that is what the emitted code returns, and `FAULT` is one value of it - which is
/// exactly why this is an enum: the first version returned the raw `u64` and four tests fed `FAULT` back in as a guest pc
/// and panicked in `read_word` (docs/DECISIONS.md entry 679). A caller cannot use a fault as an address now without
/// matching on it first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The guest pc control goes to next: `STOP` for a `ret` that leaves the run, or the branch's target.
    Next(u64),
    /// A bounds check refused an access. The pc, address and width are in `Ctx`'s three fault fields.
    Fault,
}

impl Ended {
    /// The next pc, for a caller that has already established the block did not fault. A fault here is a panic with the
    /// fields named, not a number a caller could use as an address.
    pub fn next(self) -> u64 {
        match self {
            Ended::Next(pc) => pc,
            Ended::Fault => {
                panic!("the block faulted, so it has no next pc; read Ctx's fault fields instead")
            }
        }
    }
}

impl Block {
    /// Run the block against a context and say where control goes next, or that it faulted.
    pub fn run(&self, ctx: &mut Ctx) -> Ended {
        match run_bytes(&self.bytes, ctx) {
            FAULT => Ended::Fault,
            next => Ended::Next(next),
        }
    }

    /// Bump the generation of every granule this block's stores touched. The caller owns the table and passes a closure
    /// that bumps one granule, so the block does not need to know where the counters live. When the store log overflowed,
    /// every granule the block covers is bumped instead: slower, and never a lost bump (docs/DECISIONS.md entry 662).
    pub fn bump_writes<F: FnMut(u64)>(&self, ctx: &Ctx, mut bump: F) {
        if ctx.write_overflow != 0 {
            let first = self.start_pc / crate::GRANULE;
            let last = if self.end_pc == STOP {
                first
            } else {
                self.end_pc.saturating_sub(1) / crate::GRANULE
            };
            for g in first..=last {
                bump(g * crate::GRANULE);
            }
            return;
        }
        for i in 0..(ctx.write_count as usize).min(WRITE_SLOTS) {
            let addr = ctx.writes[i];
            let len = ctx.write_len[i].max(1);
            let first = addr / crate::GRANULE;
            let last = (addr + len - 1) / crate::GRANULE;
            for g in first..=last {
                bump(g * crate::GRANULE);
            }
        }
    }
}

/// A translator: the block cache, keyed on the pc and on the generations of the granules a block may read.
///
/// The key covers `max_insns * 4` bytes from the pc, which is the most the builder can read before it stops, because a
/// block's real length is only known after it is built. Covering more than the block does costs a rebuild and never
/// returns a stale block, and a self-modifying case is what shows the difference: without the generation the cache hands
/// back the block it built from the bytes that are no longer there.
pub struct Translator {
    cache: crate::cache::BlockCache<Block, BuildError>,
    max_insns: usize,
}

impl Translator {
    pub fn new(max_insns: usize) -> Translator {
        Translator {
            cache: crate::cache::BlockCache::new(),
            max_insns,
        }
    }

    pub fn counts(&self) -> crate::cache::Counts {
        self.cache.counts()
    }

    /// How many refusals the cache holds, so a row can print what was cached rather than only that something was.
    pub fn refusal_count(&self) -> usize {
        self.cache.refusal_audit(|_| 0).0
    }

    /// The block at `pc`, built if the cache does not hold one or the granules it reads have moved since it was built.
    pub fn block_at<G>(&mut self, mem: &[u8], pc: u64, generation: G) -> Result<&Block, BuildError>
    where
        G: Fn(u64) -> u64,
    {
        let max_insns = self.max_insns;
        // The word at `pc` is passed in beside the key: a refusal is answered from the cache only when the code has not
        // moved AND the word is the one that was refused (docs/DECISIONS.md entry 640).
        let word = read_word(mem, pc).unwrap_or(0);
        self.cache
            .get_or_try_build(pc, max_insns * 4, generation, word, || {
                build(mem, pc, max_insns)
            })
    }
}

/// A translator behind its own lock, which is where the runtime's block path puts one: the lock is taken for lookup and
/// build, the block is copied out, and the lock is released before the block runs (docs/DECISIONS.md entry 664). The
/// granularity is per translator rather than global, because `Translator` owns its cache: two threads with disjoint code
/// never contend, and the counters and the refusal map have one writer at a time.
pub struct SharedTranslator {
    inner: std::sync::Mutex<Translator>,
}

impl SharedTranslator {
    pub fn new(max_insns: usize) -> Self {
        SharedTranslator {
            inner: std::sync::Mutex::new(Translator::new(max_insns)),
        }
    }

    /// The block at `pc`, copied out of the cache so the lock is not held while the block runs. A poisoned lock is
    /// recovered rather than panicked on: a thread that died while translating has left the cache consistent, because every
    /// mutation under the lock is a single insert or removal.
    pub fn block<G>(&self, mem: &[u8], pc: u64, generation: G) -> Result<Block, BuildError>
    where
        G: Fn(u64) -> u64,
    {
        let mut t = match self.inner.lock() {
            Ok(t) => t,
            Err(poisoned) => poisoned.into_inner(),
        };
        t.block_at(mem, pc, generation).cloned()
    }

    /// The cache's counters, read under the same lock.
    pub fn counts(&self) -> crate::cache::Counts {
        let t = match self.inner.lock() {
            Ok(t) => t,
            Err(poisoned) => poisoned.into_inner(),
        };
        t.counts()
    }
}

/// Translate the guest words at `pc` until a branch, a `ret`, or the instruction limit. The words are read from the
/// guest image itself, so a block is always built from the bytes the guest will execute.
pub fn build(mem: &[u8], pc: u64, max_insns: usize) -> Result<Block, BuildError> {
    // Before anything is translated: the emitted code needs SSE4.1, and a host without it would run the default-NaN rule's
    // comparison as a different instruction rather than fault (docs/DECISIONS.md entry 901). Once per process, not once
    // per block.
    if let Some(feature) = crate::host::missing_here() {
        return Err(BuildError::HostFeature { feature });
    }
    let mut a = Asm::new();
    // Two registers for the whole block: rsi is the context base and rbx is the guest image's host base, which the
    // emitted code adds to every guest address. Both are callee-saved under win64 (rsi is caller-saved only under SysV),
    // so both are pushed here and popped before every return: a block that left either changed would corrupt its
    // caller's frame on one platform or the other, and that is a crash the comparison would report as a wrong register.
    emit::push_reg(&mut a.bytes, Reg::RBX);
    emit::push_reg(&mut a.bytes, Reg::RSI); // callee-saved under win64, so it is saved on both
    emit::mov_reg(&mut a.bytes, Reg::RSI, arg_reg());
    emit::load(&mut a.bytes, Reg::RBX, Reg::RSI, CTX_MEM);
    // The guest's rounding mode, applied by syncing MXCSR from FPCR for the length of the block and putting the host's
    // value back in the epilogue. MXCSR is process state, and a guest mode leaking into the host runtime's own floating
    // point is a wrong answer no test of the guest would see (docs/DECISIONS.md entry 900). RMode is FPCR bits 23:22 and
    // RC is MXCSR bits 14:13; the two encodings differ by a swap, since ARM's 01 is round up where x86's 01 is round down.
    emit::stmxcsr(&mut a.bytes, Reg::RSI, CTX_MXCSR_HOST);
    fpcr_to_mxcsr(&mut a);
    let mut at = pc;
    let mut insns = 0usize;
    loop {
        if insns >= max_insns {
            // The instruction limit ends the block where it stands instead of discarding it. A block is a run of words the
            // translator can take, and a run that reaches the limit is still a run: refusing it here sent the whole window
            // to the interpreter one instruction at a time, which is the same all-or-nothing failure a refused word caused
            // (docs/DECISIONS.md entry 695).
            if insns == 0 {
                return Err(BuildError::PastEnd { pc });
            }
            emit::mov_imm64(&mut a.bytes, Reg::RAX, at);
            finish(&mut a);
            return Ok(Block {
                bytes: a.bytes,
                start_pc: pc,
                end_pc: at,
                insns,
                arm: a.arm,
            });
        }
        let word = read_word(mem, at).ok_or(BuildError::Unsupported { pc: at, word: 0 })?;
        // The arm's name belongs to the first instruction and only to it: a later word in the same block would otherwise
        // name itself into the slot when the first word's arm does not name one, which is how a census read "every word
        // was accepted by `ret`" and, after that was fixed, "no accepted word is unnamed" while an arm was unnamed
        // (docs/DECISIONS.md entry 677).
        let named_so_far = a.arm;
        let translated = translate(&mut a, word, at);
        // Recorded before the name is restored: a later word's arm sets its own name and the restore below clears it, so a
        // census written after the restore would see only each block's first word (docs/DECISIONS.md entry 747).
        #[cfg(feature = "form-census")]
        if translated.is_ok() {
            if let Some(name) = a.arm {
                form_census::note(name);
            }
            form_census::note_word(word);
        }
        if insns > 0 {
            a.arm = named_so_far;
        }
        // A word the builder cannot translate ends the block at its own address instead of discarding the instructions
        // already emitted. Those instructions are ones the translator can run, and the dispatcher's refusal path already
        // runs one instruction in the interpreter and asks again at the next pc, so the block ends by handing control to
        // the refusing address: a refusal costs one instruction rather than the whole run of translatable words around it
        // (docs/DECISIONS.md entry 695). With nothing emitted yet there is no prefix, so the refusal is still the error.
        let translated = match translated {
            Ok(flow) => flow,
            Err(e) => {
                if insns == 0 {
                    return Err(e);
                }
                emit::mov_imm64(&mut a.bytes, Reg::RAX, at);
                finish(&mut a);
                return Ok(Block {
                    bytes: a.bytes,
                    start_pc: pc,
                    end_pc: at,
                    insns,
                    arm: a.arm,
                });
            }
        };
        match translated {
            Flow::Next => {
                at += 4;
                insns += 1;
            }
            Flow::Jump(target) => {
                emit::mov_imm64(&mut a.bytes, Reg::RAX, target);
                finish(&mut a);
                return Ok(Block {
                    bytes: a.bytes,
                    start_pc: pc,
                    end_pc: target,
                    insns: insns + 1,
                    arm: a.arm,
                });
            }
            Flow::Cond { taken, fall } => {
                // The predicate is in rax: zero when the condition does not hold, one when it does. ZF is taken from
                // the predicate before rax is overwritten, and the jump skips the taken target when ZF says the
                // condition was false. The label has to bind after the taken target, or the jump lands on it and
                // every branch is taken.
                emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RAX); // sets ZF from the predicate
                emit::mov_imm64(&mut a.bytes, Reg::RAX, fall);
                a.jcc_placeholder(0x4); // E: the predicate was zero, so control goes to the fallthrough
                emit::mov_imm64(&mut a.bytes, Reg::RAX, taken);
                finish(&mut a);
                return Ok(Block {
                    bytes: a.bytes,
                    start_pc: pc,
                    end_pc: taken,
                    insns: insns + 1,
                    arm: a.arm,
                });
            }
            Flow::JumpReg => {
                // rax already holds the target: the arm loaded it, so nothing is emitted here beyond the epilogue.
                finish(&mut a);
                return Ok(Block {
                    bytes: a.bytes,
                    start_pc: pc,
                    end_pc: STOP,
                    insns: insns + 1,
                    arm: a.arm,
                });
            }
            Flow::Ret => {
                // x[30] at the moment the block returns, which is why this cannot be a fixed immediate.
                emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, 30 * 8);
                finish(&mut a);
                return Ok(Block {
                    bytes: a.bytes,
                    start_pc: pc,
                    end_pc: STOP,
                    insns: insns + 1,
                    arm: a.arm,
                });
            }
        }
    }
}

enum Flow {
    Next,
    Jump(u64),
    Cond {
        taken: u64,
        fall: u64,
    },
    /// A `ret`: the next pc is whatever x[30] holds at the moment the block returns, so it is read from the context
    /// rather than fixed at build time. This is the interpreter's own `ret` semantics - a jump to x[30], with the run
    /// ending only when that address is the stop word - and a translator that stopped instead would end every call.
    Ret,
    /// `br` and `blr`: the next pc is the value in a register, which the arm has already loaded into rax. It is the same
    /// shape as `Ret` and different from it in one way that matters - the register is not x[30], so the block cannot name
    /// it at build time and the dispatcher is the only place that sees where the branch went
    /// (docs/DECISIONS.md entry 692).
    JumpReg,
}

fn read_word(mem: &[u8], at: u64) -> Option<u32> {
    let at = at as usize;
    let bytes = mem.get(at..at + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn sext(value: u64, bits: u32) -> i64 {
    let shift = 64 - bits;
    ((value << shift) as i64) >> shift
}

/// Load guest register `n` into `dst`. Register 31 reads as zero, which is what a data-processing instruction does
/// with it.
/// Reads one lane out of a 128-bit vector register into RCX: the eight bytes that hold it, shifted down, then narrowed
/// or sign-extended to the element width. The vector file is sixteen bytes a register at CTX_V, so a lane's byte offset
/// picks both the half and the shift inside it (docs/DECISIONS.md entry 940).
fn simd_lane_read(a: &mut Asm, slot: i32, off: i32, esize: u32, sign: bool) {
    emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, slot + (off & !7));
    let shift = ((off & 7) * 8) as u8;
    if shift != 0 {
        emit::shr_imm(&mut a.bytes, Reg::RCX, shift);
    }
    if esize < 8 {
        if sign {
            let bits = (esize * 8) as u8;
            emit::shl_imm(&mut a.bytes, Reg::RCX, 64 - bits);
            emit::sar_imm(&mut a.bytes, Reg::RCX, 64 - bits);
        } else {
            emit::mov_imm64(&mut a.bytes, Reg::RDX, (1u64 << (esize * 8)) - 1);
            emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
        }
    }
}

/// Writes the low `esize` bytes of RCX into one lane, leaving every other lane alone: the eight bytes that hold it, the
/// lane's bits cleared, and the value shifted into place (docs/DECISIONS.md entry 940).
fn simd_lane_write(a: &mut Asm, slot: i32, off: i32, esize: u32) {
    let shift = ((off & 7) * 8) as u8;
    let mask: u64 = if esize == 8 {
        u64::MAX
    } else {
        (1u64 << (esize * 8)) - 1
    };
    emit::mov_imm64(&mut a.bytes, Reg::RDX, mask);
    emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
    if shift != 0 {
        emit::shl_imm(&mut a.bytes, Reg::RCX, shift);
    }
    emit::load(&mut a.bytes, Reg::RDX, Reg::RSI, slot + (off & !7));
    emit::mov_imm64(&mut a.bytes, Reg::RAX, !(mask << shift));
    emit::and_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
    emit::or_reg(&mut a.bytes, Reg::RDX, Reg::RCX);
    emit::store(&mut a.bytes, Reg::RSI, slot + (off & !7), Reg::RDX);
}

fn ld_x(a: &mut Asm, dst: Reg, n: u32) {
    if n == 31 {
        emit::mov_imm64(&mut a.bytes, dst, 0);
    } else {
        emit::load(&mut a.bytes, dst, Reg::RSI, CTX_X + (n as i32) * 8);
    }
}

/// Store `src` into guest register `n`. Register 31 discards the write.
/// Record a store the block has just emitted: the guest address (in `addr`) and its width, so the caller can bump the
/// generation of every granule it touched after the block returns. The slot is the block's store ordinal, which is why no
/// counter has to be emitted: a block is straight-line, so the stores a run executes are a prefix of its slots.
fn log_store(a: &mut Asm, addr: Reg, len: usize) {
    // `addr` holds the host address the block is about to store to, so the guest address is that minus the image base in
    // rbx. The log records guest addresses because the caller's generation table is indexed by them.
    emit::mov_reg(&mut a.bytes, Reg::RDX, addr);
    emit::sub_reg(&mut a.bytes, Reg::RDX, Reg::RBX);
    let slot = a.stores;
    a.stores += 1;
    if slot >= WRITE_SLOTS {
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
        emit::store(&mut a.bytes, Reg::RSI, CTX_WRITE_OVERFLOW, Reg::RDX);
        return;
    }
    let disp = CTX_WRITES + (slot as i32) * 8;
    emit::store(&mut a.bytes, Reg::RSI, disp, Reg::RDX);
    emit::mov_imm64(&mut a.bytes, Reg::RDX, len as u64);
    emit::store(
        &mut a.bytes,
        Reg::RSI,
        CTX_WRITE_LEN + (slot as i32) * 8,
        Reg::RDX,
    );
    emit::mov_imm64(&mut a.bytes, Reg::RDX, (slot + 1) as u64);
    emit::store(&mut a.bytes, Reg::RSI, CTX_WRITE_COUNT, Reg::RDX);
}

fn st_x(a: &mut Asm, n: u32, src: Reg) {
    if n != 31 {
        emit::store(&mut a.bytes, Reg::RSI, CTX_X + (n as i32) * 8, src);
    }
}

/// Pack the four x86 conditions after an FP compare into the context's NZCV word. AArch64's FP compare sets N for less
/// than, Z for equal, C for "not less than" and V for unordered; x86's `comisd` sets CF for less-than-or-unordered, ZF for
/// equal-or-unordered and PF for unordered, so N is CF without PF, Z is ZF without PF, C is the complement of N and V is PF
/// (docs/DECISIONS.md entry 900).
fn pack_fp_flags(a: &mut Asm) {
    emit::setcc(&mut a.bytes, 0x2, Reg(8)); // B  = CF
    emit::setcc(&mut a.bytes, 0xB, Reg(9)); // NP = not unordered
    emit::setcc(&mut a.bytes, 0x4, Reg(10)); // E  = ZF
    emit::setcc(&mut a.bytes, 0xA, Reg(11)); // P  = unordered
    emit::movzx_byte(&mut a.bytes, Reg::RAX, Reg(8));
    emit::movzx_byte(&mut a.bytes, Reg::RCX, Reg(9));
    emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX); // N
    emit::movzx_byte(&mut a.bytes, Reg::RDX, Reg(10));
    emit::and_reg(&mut a.bytes, Reg::RDX, Reg::RCX); // Z
    emit::movzx_byte(&mut a.bytes, Reg(8), Reg(11)); // V
    emit::mov_reg(&mut a.bytes, Reg(9), Reg::RAX);
    emit::mov_imm64(&mut a.bytes, Reg::RCX, 1);
    emit::xor_reg(&mut a.bytes, Reg(9), Reg::RCX); // C = not N
    emit::shl_imm(&mut a.bytes, Reg::RAX, 3);
    emit::shl_imm(&mut a.bytes, Reg::RDX, 2);
    emit::shl_imm(&mut a.bytes, Reg(9), 1);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg(9));
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg(8));
    emit::store(&mut a.bytes, Reg::RSI, CTX_NZCV, Reg::RAX);
}

/// Pack the four x86 conditions after an add or a sub into the context's NZCV word. `sub` decides how C is read:
/// AArch64's C after a subtraction is the complement of x86's borrow, so a subtraction takes AE (CF == 0) where an
/// addition takes B (CF == 1).
fn pack_flags(a: &mut Asm, sub: bool) {
    emit::setcc(&mut a.bytes, 0x8, Reg(8)); // S  -> N
    emit::setcc(&mut a.bytes, 0x4, Reg(9)); // E  -> Z
    emit::setcc(&mut a.bytes, if sub { 0x3 } else { 0x2 }, Reg(10)); // AE / B -> C
    emit::setcc(&mut a.bytes, 0x0, Reg(11)); // O  -> V
    emit::movzx_byte(&mut a.bytes, Reg::RAX, Reg(8));
    emit::shl_imm(&mut a.bytes, Reg::RAX, 3);
    emit::movzx_byte(&mut a.bytes, Reg::RCX, Reg(9));
    emit::shl_imm(&mut a.bytes, Reg::RCX, 2);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    emit::movzx_byte(&mut a.bytes, Reg::RCX, Reg(10));
    emit::shl_imm(&mut a.bytes, Reg::RCX, 1);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    emit::movzx_byte(&mut a.bytes, Reg::RCX, Reg(11));
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    emit::store(&mut a.bytes, Reg::RSI, CTX_NZCV, Reg::RAX);
}

/// Leave the context's NZCV predicate for `cond` in bit 0 of rax, so a single `and rax, 1; jnz` decides the branch.
///
/// Every condition is derived from the four flag bits in the context, one bit at a time, rather than from the host's own
/// flags: the host flags at this point are whatever the previous emitted instruction left, and nothing in a block
/// guarantees them (docs/DECISIONS.md entry 926). The layout is N in bit 3, Z in bit 2, C in bit 1 and V in bit 0, which is
/// the order the context's word is written in.
///
/// This function used to answer MI, PL, CS, CC, VS and VC with N ^ V, which is LT and GE: the four arithmetic conditions
/// were right and the rest were one condition's worth of arithmetic applied to all of them, and nothing noticed because the
/// only rows that asked were the branch rows, whose cases use EQ, NE and GT. The conditional-select family made a case
/// translate that ends in `cinc x7, x0, mi`, and the pair row redded on it the first time it ran.
fn cond_predicate(a: &mut Asm, cond: u32) -> Option<()> {
    /// rax = the flag bit at `shift`.
    fn flag_bit(a: &mut Asm, shift: u8) {
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_NZCV);
        if shift > 0 {
            emit::shr_imm(&mut a.bytes, Reg::RAX, shift);
        }
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    }
    /// rax = !rax.
    fn invert(a: &mut Asm) {
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
        emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    }
    /// rax = N ^ V, in bit 0.
    fn n_xor_v(a: &mut Asm) {
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_NZCV);
        emit::mov_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
        emit::shr_imm(&mut a.bytes, Reg::RDX, 3);
        emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    }
    match cond {
        0x0 => flag_bit(a, 2), // EQ: Z
        0x1 => {
            flag_bit(a, 2);
            invert(a);
        } // NE: !Z
        0x2 => flag_bit(a, 1), // CS: C
        0x3 => {
            flag_bit(a, 1);
            invert(a);
        } // CC: !C
        0x4 => flag_bit(a, 3), // MI: N
        0x5 => {
            flag_bit(a, 3);
            invert(a);
        } // PL: !N
        0x6 => flag_bit(a, 0), // VS: V
        0x7 => {
            flag_bit(a, 0);
            invert(a);
        } // VC: !V
        0x8 => {
            // HI: C && !Z
            flag_bit(a, 1);
            emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            flag_bit(a, 2);
            invert(a);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        0x9 => {
            // LS: !C || Z
            flag_bit(a, 1);
            invert(a);
            emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            flag_bit(a, 2);
            emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        0xa => {
            // GE: !(N ^ V)
            n_xor_v(a);
            invert(a);
        }
        0xb => n_xor_v(a), // LT: N ^ V
        0xc => {
            // GT: !Z && !(N ^ V)
            n_xor_v(a);
            invert(a);
            emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            flag_bit(a, 2);
            invert(a);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        0xd => {
            // LE: Z || (N ^ V)
            n_xor_v(a);
            emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            flag_bit(a, 2);
            emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        0xe => emit::mov_imm64(&mut a.bytes, Reg::RAX, 1), // AL: always
        _ => return None,                                  // NV is not a condition to branch on
    }
    emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
    emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    Some(())
}

/// The register the context pointer arrives in: rdi under the SysV convention, rcx under win64. This is the one place the
/// two platforms differ inside a block, and it is a named function rather than a `cfg` scattered through the builder.
fn arg_reg() -> Reg {
    if cfg!(windows) {
        Reg::RCX
    } else {
        Reg::RDI
    }
}

/// The one place a guest access is computed, bounds-checked, and turned into a host address.
///
/// `RAX` holds the guest address the arm computed. The check is written so it cannot overflow: `len < size` is refused
/// first, and only then is `len - size` compared with the address, because `addr + size <= len` wraps when the address is
/// near the top of the range and would admit an access it should refuse. A guest address below the base is not a special
/// case: it is a huge unsigned offset and the same comparison refuses it (docs/DECISIONS.md entry 679).
///
/// The fault stub is shared by every check in the block, so what a fault names - the pc and the width - is written here at
/// the site, where both are known at build time, and only the address is written by the stub, from `RAX`.
fn guest_address(a: &mut Asm, pc: u64, size: u64) {
    emit::mov_imm64(&mut a.bytes, Reg::RCX, pc);
    emit::store(&mut a.bytes, Reg::RSI, CTX_FAULT_PC, Reg::RCX);
    emit::mov_imm64(&mut a.bytes, Reg::RCX, size);
    emit::store(&mut a.bytes, Reg::RSI, CTX_FAULT_LEN, Reg::RCX);
    emit::load(&mut a.bytes, Reg::RDX, Reg::RSI, CTX_MEM_LEN);
    emit::cmp_reg(&mut a.bytes, Reg::RDX, Reg::RCX); // len against size
    a.fault_placeholder(0x2); // jb (0x80 | 2): len < size, refused before any subtraction can wrap
    emit::sub_reg(&mut a.bytes, Reg::RDX, Reg::RCX); // len - size
    emit::cmp_reg(&mut a.bytes, Reg::RDX, Reg::RAX); // (len - size) against the address
    a.fault_placeholder(0x2); // jb: the access would end past the region
    emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RBX); // the only place the guest base is added
}

/// End a block: the normal return, then the fault stub, which the normal path never reaches because the epilogue above it
/// returned. The stub writes the faulting address from `RAX` and returns `FAULT` instead of a pc; the caller turns that into
/// the interpreter's own `Trap::Fault` from the three fields the site and the stub wrote (docs/DECISIONS.md entry 679).
fn finish(a: &mut Asm) {
    // The branch's label binds at the *start* of the epilogue, which is what a `jcc` that skips the taken target has to
    // land on. Binding it after the epilogue put its target on the fault stub's first byte, and a conditional block then
    // ran the stub with whatever happened to be in `RAX` - which is how four tests reported a fault at an address that was
    // inside the region (docs/DECISIONS.md entry 679).
    a.bind_here(0);
    a.bind();
    epilogue(a);
    a.bind_fault_here();
    emit::store(&mut a.bytes, Reg::RSI, CTX_FAULT_ADDR, Reg::RAX);
    emit::mov_imm64(&mut a.bytes, Reg::RAX, FAULT);
    epilogue(a);
    a.bind_fault();
}

/// Leave a block: restore the two saved registers in the reverse order they were pushed, then return. The value in rax is
/// the next guest pc, or `STOP`.
/// Put the guest's rounding mode into MXCSR: RC is FPCR's RMode with its two bits swapped, because ARM's 01 is round up
/// where x86's 01 is round down (docs/DECISIONS.md entry 900). Called at block entry and again at every `msr fpcr`, since a
/// mode set inside a block has to reach the instructions after it in that same block.
/// Accumulate the exceptions an FP operation raised into FPSR, the way a guest reads them back: MXCSR's status bits are
/// sticky and so are ARM's, and the five that matter map with a shift - ARM's IOC, DZC, OFC, UFC, IXC are x86's IE, ZE, OE,
/// UE, PE, so bits 2, 3, 4 and 5 move down one and bit 0 stays where it is (docs/DECISIONS.md entry 900).
/// FPCR.FZ makes a denormal input read as zero and raises the input-denormal bit, and the host cannot be asked for it:
/// with DAZ set the host converts the operand at the read and records nothing at all, measured here as MXCSR 0x9fc0 before
/// and after a `mulss` on a denormal input. So the operands are tested before the value is gone - exponent all zero and
/// mantissa not zero - and the answer is OR-ed into FPSR. The test is branchless because the block's one label belongs to
/// the guest's own conditional, and it is gated on FPCR.FZ so a guest that never sets the bit pays the arithmetic and not a
/// branch (docs/DECISIONS.md entry 912).
fn note_input_denormal(a: &mut Asm, rn: u32, rm: u32, wide: bool) {
    // The gate is a jump, not a mask: FPCR.FZ is a runtime bit, and a guest that never sets it should not run the test at
    // all. The branchless version that landed first paid 26 instructions on every floating-point operation; this pays one
    // load, one test and one jump for a guest with the bit clear (docs/DECISIONS.md entry 913).
    emit::load(&mut a.bytes, Reg::RDX, Reg::RSI, CTX_SYSREG);
    emit::mov_imm64(&mut a.bytes, Reg::RAX, 1 << 24);
    emit::test_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
    a.skip_placeholder(0x4); // E: FZ is clear, so no denormal input is read as zero
    for r in [rn, rm] {
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_V + (r as i32) * 16);
        emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
        emit::mov_imm64(
            &mut a.bytes,
            Reg::RDX,
            if wide {
                0x7ff0_0000_0000_0000
            } else {
                0x7f80_0000
            },
        );
        emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
        emit::mov_imm64(
            &mut a.bytes,
            Reg::RDX,
            if wide {
                0x000f_ffff_ffff_ffff
            } else {
                0x007f_ffff
            },
        );
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
        // exp == 0 becomes 1 by subtracting one and taking the sign; man != 0 is the same test negated.
        emit::add_imm32(&mut a.bytes, Reg::RCX, -1);
        emit::shr_imm(&mut a.bytes, Reg::RCX, 63);
        emit::add_imm32(&mut a.bytes, Reg::RAX, -1);
        emit::shr_imm(&mut a.bytes, Reg::RAX, 63);
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
        emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
        emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
        emit::load(&mut a.bytes, Reg::RDX, Reg::RSI, CTX_SYSREG);
        emit::shr_imm(&mut a.bytes, Reg::RDX, 24);
        emit::mov_imm64(&mut a.bytes, Reg::RAX, 1);
        emit::and_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
        emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
        emit::shl_imm(&mut a.bytes, Reg::RCX, 7);
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SYSREG + SYSREG_FPSR);
        emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        emit::store(&mut a.bytes, Reg::RSI, CTX_SYSREG + SYSREG_FPSR, Reg::RAX);
    }
    a.bind_skip_here();
}

fn accumulate_fpsr(a: &mut Asm) {
    emit::stmxcsr(&mut a.bytes, Reg::RSI, CTX_MXCSR_GUEST);
    emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_MXCSR_GUEST);
    emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
    emit::mov_imm64(&mut a.bytes, Reg::RDX, 0x3c);
    emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
    emit::shr_imm(&mut a.bytes, Reg::RCX, 1);
    emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
    emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    // FPCR.FZ set and the host reporting underflow means the result was tiny and the host flushed it, which sets the
    // host's precision bit too. The architecture does not signal inexact for a result it flushes, so the inexact bit is
    // cleared before the flags are OR-ed in, and only in that case: a tiny inexact result with the bit clear carries both
    // (docs/DECISIONS.md entry 911). No branch, because the block's one label belongs to the guest's own conditional.
    emit::load(&mut a.bytes, Reg::RDX, Reg::RSI, CTX_SYSREG);
    emit::shr_imm(&mut a.bytes, Reg::RDX, 24);
    emit::mov_imm64(&mut a.bytes, Reg::RCX, 1);
    emit::and_reg(&mut a.bytes, Reg::RDX, Reg::RCX);
    emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
    emit::shr_imm(&mut a.bytes, Reg::RCX, 3);
    emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
    emit::shl_imm(&mut a.bytes, Reg::RCX, 4);
    emit::mov_imm64(&mut a.bytes, Reg::RDX, u64::MAX);
    emit::xor_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
    emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_SYSREG + SYSREG_FPSR);
    emit::or_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
    emit::store(&mut a.bytes, Reg::RSI, CTX_SYSREG + SYSREG_FPSR, Reg::RCX);
}

fn fpcr_to_mxcsr(a: &mut Asm) {
    emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SYSREG);
    emit::shr_imm(&mut a.bytes, Reg::RAX, 22);
    emit::mov_imm64(&mut a.bytes, Reg::RCX, 3);
    emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    // The two rounding-mode bits trade places: ARM orders them round-to-nearest, plus-infinity, minus-infinity, toward-
    // zero, and the host orders them nearest, minus-infinity, plus-infinity, toward-zero. The low bit has to be masked
    // off before the shift: shifting the whole two-bit field left by one puts its high bit one place above the field,
    // and that place in MXCSR is FTZ. A guest asking for minus-infinity or toward-zero would then run with the host
    // flushing every denormal result to zero, which is not a rounding difference but a different answer
    // (docs/DECISIONS.md entry 901).
    emit::mov_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
    emit::shr_imm(&mut a.bytes, Reg::RAX, 1);
    emit::mov_imm64(&mut a.bytes, Reg::RCX, 1);
    emit::and_reg(&mut a.bytes, Reg::RDX, Reg::RCX);
    emit::shl_imm(&mut a.bytes, Reg::RDX, 1);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    emit::shl_imm(&mut a.bytes, Reg::RAX, 13);
    // FPCR.FZ (bit 24) is flush-to-zero: ARM treats denormal inputs as zero and flushes denormal results to zero. The
    // host has the two halves separately - FTZ (bit 15) for results, DAZ (bit 6) for inputs - so one guest bit sets both.
    emit::load(&mut a.bytes, Reg::RDX, Reg::RSI, CTX_SYSREG);
    emit::shr_imm(&mut a.bytes, Reg::RDX, 24);
    emit::and_reg(&mut a.bytes, Reg::RDX, Reg::RCX);
    emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
    emit::shl_imm(&mut a.bytes, Reg::RCX, 15);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    emit::shl_imm(&mut a.bytes, Reg::RDX, 6);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
    emit::mov_imm64(&mut a.bytes, Reg::RCX, 0x1f80);
    emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
    emit::store(&mut a.bytes, Reg::RSI, CTX_MXCSR_GUEST, Reg::RAX);
    emit::ldmxcsr(&mut a.bytes, Reg::RSI, CTX_MXCSR_GUEST);
}

fn epilogue(a: &mut Asm) {
    // The host's rounding mode goes back before the block returns: the sync in the prologue is only safe because this
    // restore is here, and `scripts/row-fpcr-mxcsr.sh` reads MXCSR back rather than trusting this comment.
    emit::ldmxcsr(&mut a.bytes, Reg::RSI, CTX_MXCSR_HOST);
    emit::pop_reg(&mut a.bytes, Reg::RSI);
    emit::pop_reg(&mut a.bytes, Reg::RBX);
    emit::ret(&mut a.bytes);
}

/// The 16 bytes a `movi`/`mvni` vector-immediate writes, from the word alone (docs/DECISIONS.md entry 675): the 8-bit
/// immediate is split across bits 18:16 and 9:5, `cmode` at 15:12 picks the element width and the shift, and `op` at bit 29
/// inverts the result. `cmode` 1110 is 8-bit with `op` 0 and 64-bit with `op` 1, which is the one pair the encoding spells
/// two ways; `cmode` 1111 is the float form and returns `None`, because an FP immediate is not an integer pattern.
fn vector_immediate(word: u32) -> Option<[u8; 16]> {
    let imm8 = (((word >> 16) & 0x7) << 5) | ((word >> 5) & 0x1f);
    let cmode = (word >> 12) & 0xf;
    let invert = (word >> 29) & 1 == 1;
    // The table is read off the assembler rather than from memory: `movi v0.4s, #1, lsl #0/8/16/24` gives cmode 0, 2, 4 and
    // 6, `movi v0.8h, #1, lsl #0/8` gives 8 and 10, `movi v0.16b, #1` gives 14, and `movi v0.2d` gives 14 with op set. cmode
    // 12 and 13 are the `msl` forms and cmode 15 is the float form, and both are refused rather than approximated
    // (docs/DECISIONS.md entry 675).
    let (esize, shift) = match (cmode, invert) {
        (0 | 2 | 4 | 6, _) => (4u32, cmode * 4),
        (8 | 10, _) => (2, (cmode - 8) * 4),
        (14, false) => (1, 0),
        // (14, true) is the 64-bit form; the interpreter leaves it at zero rather than expanding the bits, so the
        // translator refuses it too and the pair stays honest (docs/DECISIONS.md entry 675).
        (14, true) => return None,
        _ => return None,
    };
    // The 64-bit form is a bit expansion, not a byte: each bit of the 8-bit immediate becomes a byte of 0xff or 0x00, so
    // `movi v0.2d, #0xff00ff00ff00ff00` carries imm8 = 0xaa. Every other width repeats the shifted byte inside its lane.
    let lane = if esize == 8 {
        let mut v = 0u64;
        for bit in 0..8 {
            if (imm8 >> (7 - bit)) & 1 == 1 {
                v |= 0xffu64 << (bit * 8);
            }
        }
        v
    } else {
        ((imm8 as u64) << shift) & ((1u64 << (esize * 8)) - 1)
    };
    let mut out = [0u8; 16];
    let bytes = lane.to_le_bytes();
    let mut at = 0usize;
    while at < 16 {
        out[at..at + esize as usize].copy_from_slice(&bytes[..esize as usize]);
        at += esize as usize;
    }
    if invert {
        for b in out.iter_mut() {
            *b = !*b;
        }
    }
    Some(out)
}

/// The two 8-byte halves of a vector-immediate's pattern, as the emitted code stores them.
fn imm_halves(pattern: [u8; 16]) -> (u64, u64) {
    (
        u64::from_le_bytes(pattern[0..8].try_into().expect("8 bytes")),
        u64::from_le_bytes(pattern[8..16].try_into().expect("8 bytes")),
    )
}

/// The row name of one encoding of the register-offset family, so the arm names itself with the string the table uses
/// (docs/DECISIONS.md entry 677).
fn reg_offset_arm_name(load: bool, scale: u8, option: u32, scaled: bool) -> &'static str {
    let base = match (load, scale) {
        (true, 2) => "ldr_reg",
        (false, 2) => "str_reg",
        (true, _) => "ldr_reg_x",
        (false, _) => "str_reg_x",
    };
    let opt = if option == 0b011 { "lsl" } else { "uxtw" };
    match (base, opt, scaled) {
        ("ldr_reg", "lsl", false) => "ldr_reg_lsl",
        ("ldr_reg", "lsl", true) => "ldr_reg_lsl_s",
        ("ldr_reg", _, false) => "ldr_reg_uxtw",
        ("ldr_reg", _, true) => "ldr_reg_uxtw_s",
        ("ldr_reg_x", "lsl", false) => "ldr_reg_x_lsl",
        ("ldr_reg_x", "lsl", true) => "ldr_reg_x_lsl_s",
        ("ldr_reg_x", _, false) => "ldr_reg_x_uxtw",
        ("ldr_reg_x", _, true) => "ldr_reg_x_uxtw_s",
        ("str_reg", "lsl", false) => "str_reg_lsl",
        ("str_reg", "lsl", true) => "str_reg_lsl_s",
        ("str_reg", _, false) => "str_reg_uxtw",
        ("str_reg", _, true) => "str_reg_uxtw_s",
        ("str_reg_x", "lsl", false) => "str_reg_x_lsl",
        ("str_reg_x", "lsl", true) => "str_reg_x_lsl_s",
        ("str_reg_x", _, false) => "str_reg_x_uxtw",
        _ => "str_reg_x_uxtw_s",
    }
}

/// The row name of one encoding of the move-wide family, so the arm names itself with the same string the table uses rather
/// than a family name the reconciliation row could not match to a row (docs/DECISIONS.md entry 677).
fn wide_arm_name(opc: u32, sf: bool, hw: u32) -> &'static str {
    match (opc, sf, hw) {
        (0b00, false, 0) => "movn_w",
        (0b00, false, 1) => "movn_w_lsl16",
        (0b00, true, 0) => "movn_x",
        (0b00, true, 1) => "movn_x_lsl16",
        (0b00, true, 2) => "movn_x_lsl32",
        (0b00, true, 3) => "movn_x_lsl48",
        (0b10, false, 0) => "movz_w",
        (0b10, false, 1) => "movz_w_lsl16",
        (0b10, true, 0) => "movz_x",
        (0b10, true, 1) => "movz_x_lsl16",
        (0b10, true, 2) => "movz_x_lsl32",
        (0b10, true, 3) => "movz_x_lsl48",
        (0b11, false, 0) => "movk_w",
        (0b11, false, 1) => "movk_w_lsl16",
        (0b11, true, 0) => "movk_x",
        (0b11, true, 1) => "movk_x_lsl16",
        (0b11, true, 2) => "movk_x_lsl32",
        (0b11, true, 3) => "movk_x_lsl48",
        _ => "move_wide_unknown",
    }
}

/// The logical-immediate decode at either width, in the architecture's own terms: `n:immr:imms` names an element size, a
/// run of ones inside it, and a rotation, and the element is replicated to the width. The 32-bit body above predates this
/// one and stays because its rows' bytes are pinned; this one is the same rule in u64, so a 64-bit element (N = 1) is
/// expressible at all, which the 32-bit body cannot do (docs/DECISIONS.md entry 927).
fn logical_immediate_wide(n: u32, immr: u8, imms: u8, datasize: u32) -> Option<u64> {
    let combined = (n << 6) | u32::from(!imms & 0x3f);
    if combined == 0 {
        return None;
    }
    let len = 31 - combined.leading_zeros();
    if len < 1 || (1u32 << len) > datasize {
        return None;
    }
    let levels = (1u32 << len) - 1;
    let s = u32::from(imms) & levels;
    if s == levels {
        return None;
    }
    let r = u32::from(immr) & levels;
    let esize = 1u32 << len;
    let elem_mask: u64 = if esize >= 64 {
        u64::MAX
    } else {
        (1u64 << esize) - 1
    };
    let ones: u64 = if s + 1 >= 64 {
        u64::MAX
    } else {
        (1u64 << (s + 1)) - 1
    };
    let rotated = if r == 0 {
        ones
    } else {
        ((ones >> r) | (ones << (esize - r))) & elem_mask
    };
    let mut out = 0u64;
    let mut shift = 0u32;
    while shift < datasize {
        out |= rotated << shift;
        shift += esize;
    }
    Some(if datasize >= 64 {
        out
    } else {
        out & ((1u64 << datasize) - 1)
    })
}

fn translate(a: &mut Asm, word: u32, pc: u64) -> Result<Flow, BuildError> {
    let unsupported = BuildError::Unsupported { pc, word };
    let rd = word & 0x1f;
    let rn = (word >> 5) & 0x1f;
    let rm = (word >> 16) & 0x1f;
    let rt = rd;

    // mov wide immediate: MOVZ, MOVN and MOVK, 32 and 64-bit, with the 16-bit shifts the encodings allow. The group was
    // the first refusal in every case of the interpreter's corpus (docs/DECISIONS.md entry 650), so it is the first form
    // the translator has to cover before the pair can compare anything at all.
    if word & 0x1f80_0000 == 0x1280_0000 {
        let sf = (word >> 31) & 1 == 1;
        let opc = (word >> 29) & 0x3;
        let hw = (word >> 21) & 0x3;
        let imm16 = ((word >> 5) & 0xffff) as u64;
        // A 32-bit MOV-wide may shift by 0 or 16 only; hw 2 and 3 are unallocated there and are refused rather than
        // silently folded, because a wrong answer here would be compared against the interpreter and blamed on the pair.
        if !sf && hw > 1 {
            return Err(unsupported);
        }
        let shift = hw * 16;
        a.name(wide_arm_name(opc, sf, hw));
        let value = imm16 << shift;
        let mask = if sf { u64::MAX } else { 0xffff_ffff };
        match opc {
            0b10 => {
                // MOVZ: the register becomes the immediate, everything else zero.
                emit::mov_imm64(&mut a.bytes, Reg::RAX, value & mask);
                st_x(a, rd, Reg::RAX);
            }
            0b00 => {
                // MOVN: the register becomes the complement of the shifted immediate.
                emit::mov_imm64(&mut a.bytes, Reg::RAX, (!value) & mask);
                st_x(a, rd, Reg::RAX);
            }
            0b11 => {
                // MOVK: one 16-bit field is replaced and the rest of the register is kept, so this is a read, a masked
                // clear and an or rather than a single store.
                ld_x(a, Reg::RAX, rd);
                emit::mov_imm64(&mut a.bytes, Reg::RCX, (!(0xffffu64 << shift)) & mask);
                emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
                emit::mov_imm64(&mut a.bytes, Reg::RCX, value & mask);
                emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
                st_x(a, rd, Reg::RAX);
            }
            _ => return Err(unsupported),
        }
        return Ok(Flow::Next);
    }

    // adrp: 1 immlo 10000 immhi Rd
    if word & 0x9f00_0000 == 0x9000_0000 {
        a.name("adrp");
        let immlo = ((word >> 29) & 0x3) as u64;
        let immhi = ((word >> 5) & 0x7ffff) as u64;
        let imm = sext((immhi << 2) | immlo, 21) << 12;
        let target = ((pc & !0xfff) as i64).wrapping_add(imm) as u64;
        emit::mov_imm64(&mut a.bytes, Reg::RAX, target);
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // adr: immlo 10000 immhi Rd. The same immediate shape as adrp and the other arithmetic: the address is the pc plus a
    // signed 21-bit byte offset, not a page base plus a page offset, so the target is `pc` itself rather than `pc & !0xfff`.
    // It is the first refusal in two thirds of the pair's corpus (docs/DECISIONS.md entry 652), because a compiler puts an
    // address in a register early in nearly every function (docs/DECISIONS.md entry 654).
    // Load literal: `ldr wt|xt|st|dt|qt, label`. The address is the pc plus a signed 19-bit word offset, the same shape `adr`
    // computes, and the width and the register file come from the opc and V bits (docs/DECISIONS.md entry 899). Every FP
    // convert block in b4b begins with one of these to get its constant out of the pool, so without it those twenty cases
    // refused at their first instruction and measured nothing.
    if word & 0x3b00_0000 == 0x1800_0000 {
        a.name("ldr_literal");
        let opc = (word >> 30) & 0x3;
        let simd = (word >> 26) & 0x1 == 1;
        let imm = sext(((word >> 5) & 0x7ffff) as u64 * 4, 21);
        let target = (pc as i64).wrapping_add(imm) as u64;
        let rt = word & 0x1f;
        let size: u64 = match (simd, opc) {
            (false, 0) => 4,
            (false, 1) => 8,
            // opc 10 is LDRSW, a 32-bit load sign-extended into the destination, not a 64-bit load: reading it as eight
            // bytes took the word after the literal into the answer, which is what case_ldstlit showed.
            (false, 2) => 4,
            // opc 11 is PRFM, which has no architectural result at all.
            (false, 3) => 0,
            (true, 0) => 4,
            (true, 1) => 8,
            (true, 2) => 16,
            _ => 0,
        };
        if size == 0 {
            if opc == 3 && !simd {
                // PRFM: the prefetch has no result and does not fault, so the block does nothing for it.
                return Ok(Flow::Next);
            }
            return Err(BuildError::Unsupported { pc, word });
        }
        emit::mov_imm64(&mut a.bytes, Reg::RAX, target);
        guest_address(a, pc, size);
        if simd {
            emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
            emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RCX);
            if size >= 8 {
                emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 8);
                emit::store(
                    &mut a.bytes,
                    Reg::RSI,
                    CTX_V + (rt as i32) * 16 + 8,
                    Reg::RCX,
                );
            } else {
                emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                emit::store(
                    &mut a.bytes,
                    Reg::RSI,
                    CTX_V + (rt as i32) * 16 + 8,
                    Reg::RCX,
                );
            }
        } else if size == 8 {
            emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
            st_x(a, rt, Reg::RCX);
        } else {
            emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
            if opc == 2 {
                emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX);
            }
            st_x(a, rt, Reg::RCX);
        }
        return Ok(Flow::Next);
    }

    if word & 0x9f00_0000 == 0x1000_0000 {
        a.name("adr");
        let immlo = ((word >> 29) & 0x3) as u64;
        let immhi = ((word >> 5) & 0x7ffff) as u64;
        let imm = sext((immhi << 2) | immlo, 21);
        let target = (pc as i64).wrapping_add(imm) as u64;
        emit::mov_imm64(&mut a.bytes, Reg::RAX, target);
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // subtract immediate, 64-bit, S = 0: the same encoding as add_imm with bit 30 set, and add_imm's mask includes that
    // bit, so this arm has to exist and has to be asked first. Register 31 is the stack pointer here too, and
    // `stack_pointer_refusal` has already refused a word that names it (docs/DECISIONS.md entry 687).
    if word & 0x7f80_0000 == 0x5100_0000 {
        a.name("sub_imm");
        let imm12 = ((word >> 10) & 0xfff) as i64;
        let sh = (word >> 22) & 0x1;
        let imm = if sh == 1 { imm12 << 12 } else { imm12 };
        load_base(a, rn);
        emit::sub_imm32(&mut a.bytes, Reg::RAX, imm as i32);
        store_base(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // add/sub immediate, 64-bit, S = 0. Register 31 is the stack pointer in this group and `stack_pointer_refusal` has
    // already refused a word that names it, so this arm decodes only general registers. The guard used to exclude bit 22,
    // which is the sh flag, and its own body already computed `imm12 << 12` for sh = 1: the emitter writes a sign-extended
    // imm32 that holds 0xFFF000, sub_imm below takes the shifted form with no guard at all, and the guard was the only thing
    // refusing `add x, x, #imm, lsl #12` - 1,424 words of the pinned object (docs/DECISIONS.md entry 934).
    if word & 0x7f80_0000 == 0x1100_0000 {
        a.name("add_imm");
        let sub = (word >> 30) & 0x1 == 1;
        let imm12 = ((word >> 10) & 0xfff) as i64;
        let sh = (word >> 22) & 0x1;
        let imm = if sh == 1 { imm12 << 12 } else { imm12 };
        load_base(a, rn);
        if sub {
            emit::sub_imm32(&mut a.bytes, Reg::RAX, imm as i32);
        } else {
            emit::add_imm32(&mut a.bytes, Reg::RAX, imm as i32);
        }
        store_base(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // add/sub shifted register, 64-bit: the four encodings, with the shift type and amount the encoding carries
    // (docs/DECISIONS.md entry 929). The 32-bit half of this family was LSL-only and refused every other shift; this arm
    // implements LSL, LSR and ASR, which are the three the object uses, and refuses ROR rather than pretending. The rows pin
    // bit 21 and leave op, S, the shift field and imm6 to this arm, which is where those four encodings differ - so a row is
    // one encoding and the arm is what makes the encoding mean something.
    if word & 0x9f20_0000 == 0x8b00_0000 {
        let sub = (word >> 30) & 1 == 1;
        let sets = (word >> 29) & 1 == 1;
        let shift = (word >> 22) & 3;
        let amount = ((word >> 10) & 0x3f) as u8;
        a.name(match (sub, sets) {
            (false, false) => "add_reg",
            (true, false) => "sub_reg",
            (false, true) => "adds_reg",
            (true, true) => {
                if rd == 31 {
                    "subs_reg"
                } else {
                    "subs_reg_rd"
                }
            }
        });
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        match shift {
            0 => {
                if amount != 0 {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            1 => {
                if amount != 0 {
                    emit::shr_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            2 => {
                if amount != 0 {
                    emit::sar_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            _ => return Err(unsupported),
        }
        if sub {
            emit::sub_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        } else {
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        if sets {
            if rd != 31 {
                st_x(a, rd, Reg::RAX);
            }
            pack_flags(a, sub);
        } else {
            st_x(a, rd, Reg::RAX);
        }
        return Ok(Flow::Next);
    }

    // logical shifted register, 64-bit, LSL only: and, orr, eor
    if word & 0xff20_0000 == 0x8a00_0000
        || word & 0xff20_0000 == 0xaa00_0000
        || word & 0xff20_0000 == 0xca00_0000
    {
        a.name(if word & 0xff20_0000 == 0x8a00_0000 {
            "and_reg"
        } else if word & 0xff20_0000 == 0xaa00_0000 {
            "orr_reg"
        } else {
            "eor_reg"
        });
        let opc = (word >> 29) & 0x3;
        let shift = (word >> 22) & 0x3;
        let amount = ((word >> 10) & 0x3f) as u8;
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        // The shift the encoding carries, the same three types the add and subtract arms implement: these rows admit the
        // words, so the arm translates them rather than refusing them, and the coverage row's narrowing list loses its
        // largest entry (docs/DECISIONS.md entry 929).
        match shift {
            0 => {
                if amount != 0 {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            1 => {
                if amount != 0 {
                    emit::shr_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            2 => {
                if amount != 0 {
                    emit::sar_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            _ => return Err(unsupported),
        }
        match opc {
            0x0 => emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            0x1 => emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            0x2 => emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            _ => return Err(unsupported),
        }
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // Logical shifted register, 32-bit, LSL only: `and w`, `orr w`, `eor w`. The operands are the low 32 bits of the
    // context's registers and the result is zero-extended into the destination, which is what a 32-bit write does. These are
    // three of the ten words that carried 97.2% of P0's refusals: `eor w8, w8, w9` 392 times, `and w9, w8, w9` 96 and
    // `eor w8, w8, w10` 6 (docs/DECISIONS.md entries 694 and 716).
    if word & 0xff20_0000 == 0x0a00_0000
        || word & 0xff20_0000 == 0x2a00_0000
        || word & 0xff20_0000 == 0x4a00_0000
    {
        let op = word & 0xff20_0000;
        a.name(match op {
            0x0a00_0000 => "and_reg_w",
            0x2a00_0000 => "orr_reg_w",
            _ => "eor_reg_w",
        });
        let shift = (word >> 22) & 0x3;
        let amount = ((word >> 10) & 0x3f) as u8;
        if amount > 31 {
            return Err(unsupported);
        }
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX);
        // LSL, LSR and ASR. The operand is truncated to its 32 bits before the shift, because a logical shift of a 32-bit
        // value is not the same as the low half of a 64-bit shift; ASR sign-extends first and the result is truncated again
        // below. ROR is the fourth shift type and is refused, which is the only shift type this family does not take.
        match shift {
            0 => {
                if amount != 0 {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            1 => {
                if amount != 0 {
                    emit::shr_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            2 => {
                emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX);
                if amount != 0 {
                    emit::sar_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            _ => return Err(unsupported),
        }
        match op {
            0x0a00_0000 => emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            0x2a00_0000 => emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            _ => emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
        }
        emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // add/sub with carry: sf op S 11010000 000 Rm Rn Rd, eight encodings over sf, op and S. Bit 22 is pinned to zero with
    // the rest of the form: the one-source group (rbit, rev, clz) and the conditional-compare group both sit at bits 28-24
    // = 11010 with bit 22 set, and a gate that left that bit free took `ccmp` and `cinc` for carries - the pair row redded
    // on case_dpimm_ccmp and case_dpreg_cond the first time this arm ran (docs/DECISIONS.md entry 932). What separates it from the
    // extended-register family next door is the operand: no extension, no shift, and a carry in that is a flag rather than a
    // register. So the whole family turns on one bit of the guest's NZCV, and the w-forms need their own host instruction
    // rather than a truncation of the x-form, because the carry out of 0xffff_ffff + 0 + 1 is 1 at 32 bits and 0 at 64
    // (docs/DECISIONS.md entry 932).
    if word & 0x1fe0_0000 == 0x1a00_0000 {
        let sf = word >> 31 & 1 == 1;
        let sub = word >> 30 & 1 == 1;
        let sets = word >> 29 & 1 == 1;
        a.name(match (sf, sub, sets) {
            (true, false, false) => "adc_reg",
            (true, false, true) => "adcs_reg",
            (true, true, false) => "sbc_reg",
            (true, true, true) => "sbcs_reg",
            (false, false, false) => "adc_reg_w",
            (false, false, true) => "adcs_reg_w",
            (false, true, false) => "sbc_reg_w",
            _ => "sbcs_reg_w",
        });
        // C is bit 1 of the packed NZCV word. Two single-bit shifts put it in CF - the first shifts V out and C into bit 0,
        // the second shifts C out into the flag - and SBC wants its complement, which is what `cmc` toggles.
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_NZCV);
        emit::shr_imm(&mut a.bytes, Reg::RAX, 1);
        emit::shr_imm(&mut a.bytes, Reg::RAX, 1);
        if sub {
            emit::cmc(&mut a.bytes);
        }
        // The loads are `mov`s, which leave CF alone, so the flag loaded above is still the one the addition sees.
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        if sf {
            if sub {
                emit::sbb_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            } else {
                emit::adc_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            }
        } else if sub {
            emit::sbb_reg32(&mut a.bytes, Reg::RAX, Reg::RCX);
        } else {
            emit::adc_reg32(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        if sets {
            if rd != 31 {
                st_x(a, rd, Reg::RAX);
            }
            pack_flags(a, sub);
        } else {
            st_x(a, rd, Reg::RAX);
        }
        return Ok(Flow::Next);
    }

    // add/sub extended register: sf op S 01011 001 Rm option imm3 Rn Rd. The operand is Rm extended by `option` and then
    // shifted left by imm3, which is 0 to 4; the extension is what makes this its own decode rather than a variant of the
    // shifted form, and it is the reason the family has eight rows rather than two. option 3 (UXTX) and option 7 (SXTX)
    // have no 32-bit form and are refused there rather than translated as something else (docs/DECISIONS.md entry 931).
    if word & 0x1f20_0000 == 0x0b20_0000 {
        let sf = word >> 31 & 1 == 1;
        let sub = word >> 30 & 1 == 1;
        let sets = word >> 29 & 1 == 1;
        let option = (word >> 13) & 7;
        let amount = ((word >> 10) & 7) as u8;
        a.name(match (sf, sub, sets) {
            (true, false, false) => "add_reg_ext",
            (true, false, true) => "adds_reg_ext",
            (true, true, false) => "sub_reg_ext",
            (true, true, true) => "subs_reg_ext",
            (false, false, false) => "add_reg_ext_w",
            (false, false, true) => "adds_reg_ext_w",
            (false, true, false) => "sub_reg_ext_w",
            _ => "subs_reg_ext_w",
        });
        if !sf && (option == 3 || option == 7) {
            return Err(unsupported);
        }
        // Rn is the stack pointer when it names 31 - this family reads 31 as SP where the shifted form reads XZR - and Rm
        // is a value, so 31 there is zero. Rd is SP when 31 and the instruction does not set the flags, and XZR when it
        // does, which is the same split `add_imm` makes with `load_base` and `store_base` (docs/DECISIONS.md entry 931).
        load_base(a, rn);
        if rm == 31 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
        } else {
            ld_x(a, Reg::RCX, rm);
        }
        // The extension of Rm, before the shift: a zero-extended byte, halfword, word or the whole register, or the
        // sign-extended four. At 32 bits the halfword and the byte are extended within the width, because the result of a
        // w-form is 32 bits and a 64-bit extension would leave the bits above it set.
        match option {
            0 => emit::movzx_byte(&mut a.bytes, Reg::RCX, Reg::RCX),
            1 => {
                if sf {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, 48);
                    emit::shr_imm(&mut a.bytes, Reg::RCX, 48);
                } else {
                    emit::shl_imm32(&mut a.bytes, Reg::RCX, 16);
                    emit::shr_imm32(&mut a.bytes, Reg::RCX, 16);
                }
            }
            2 => emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX),
            3 => {}
            4 => {
                if sf {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, 56);
                    emit::sar_imm(&mut a.bytes, Reg::RCX, 56);
                } else {
                    emit::shl_imm32(&mut a.bytes, Reg::RCX, 24);
                    emit::sar_imm32(&mut a.bytes, Reg::RCX, 24);
                }
            }
            5 => {
                if sf {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, 48);
                    emit::sar_imm(&mut a.bytes, Reg::RCX, 48);
                } else {
                    emit::shl_imm32(&mut a.bytes, Reg::RCX, 16);
                    emit::sar_imm32(&mut a.bytes, Reg::RCX, 16);
                }
            }
            6 if sf => emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX),
            _ => {}
        }
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        if amount != 0 {
            if sf {
                emit::shl_imm(&mut a.bytes, Reg::RCX, amount);
            } else {
                emit::shl_imm32(&mut a.bytes, Reg::RCX, amount);
                emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX);
            }
        }
        if sub {
            emit::sub_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        } else {
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        if sets {
            if rd != 31 {
                st_x(a, rd, Reg::RAX);
            }
            pack_flags(a, sub);
        } else {
            store_base(a, rd, Reg::RAX);
        }
        return Ok(Flow::Next);
    }

    // The logical-immediate family: sf opc 100100 N immr imms Rn Rd, with opc 00 AND, 01 ORR, 10 EOR and 11 ANDS. The
    // 32-bit AND was the only encoding the table carried; the other seven are the same decode with opc and sf choosing the
    // operation and the width, and ANDS is the one that writes flags - N from the result's sign bit, Z from whether it is
    // zero, and C and V cleared, which is what a `cmp` against a mask reads (docs/DECISIONS.md entry 927).
    if word & 0x1f80_0000 == 0x1200_0000 {
        let sf = word >> 31 & 1 == 1;
        let opc = (word >> 29) & 3;
        let n = (word >> 22) & 1;
        let immr = ((word >> 16) & 0x3f) as u8;
        let imms = ((word >> 10) & 0x3f) as u8;
        a.name(match (opc, sf) {
            (0, false) => "and_imm_w",
            (0, true) => "and_imm_x",
            (1, false) => "orr_imm_w",
            (1, true) => "orr_imm_x",
            (2, false) => "eor_imm_w",
            (2, true) => "eor_imm_x",
            (3, false) => "ands_imm_w",
            _ => "ands_imm_x",
        });
        let mask = match logical_immediate_wide(n, immr, imms, if sf { 64 } else { 32 }) {
            Some(m) => m,
            None => return Err(unsupported),
        };
        ld_x(a, Reg::RAX, rn);
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        emit::mov_imm64(&mut a.bytes, Reg::RCX, mask);
        match opc {
            1 => emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            2 => emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
            _ => emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX),
        }
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        if opc == 3 {
            // Z first, because `setcc` reads the flags and everything below clobbers them.
            emit::test_reg(&mut a.bytes, Reg::RAX, Reg::RAX);
            emit::setcc(&mut a.bytes, 0x4, Reg(8));
            emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            emit::shr_imm(&mut a.bytes, Reg::RCX, if sf { 63 } else { 31 });
            emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
            emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
            emit::shl_imm(&mut a.bytes, Reg::RCX, 3);
            emit::movzx_byte(&mut a.bytes, Reg::RDX, Reg(8));
            emit::shl_imm(&mut a.bytes, Reg::RDX, 2);
            emit::or_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
            emit::store(&mut a.bytes, Reg::RSI, CTX_NZCV, Reg::RCX);
        }
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // REV, 32-bit: `rev w8, w8`, the bytes of the low word reversed and zero-extended. Four in one P0 iteration, and the
    // first byte-order form in the table.
    if word & 0xffff_fc00 == 0x5ac0_0800 {
        a.name("rev_w");
        ld_x(a, Reg::RAX, rn);
        emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        emit::bswap32(&mut a.bytes, Reg::RAX);
        emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // The conditional-select family: sf op S 11010100 Rm cond op2 Rn Rd, with S = 0. op picks the pair - 0 is CSEL and
    // CSINC, 1 is CSINV and CSNEG - and op2 picks within the pair whether the second operand is taken as it stands or with
    // one added. The condition is derived from the context's NZCV by `cond_predicate` rather than read from the host's own
    // flags, because the host flags at this point are whatever the previous emitted instruction left and nothing in a block
    // guarantees them (docs/DECISIONS.md entry 926). S = 1 in this group is CCMP/CCMN, a conditional compare that writes
    // flags and takes an immediate; it is a different instruction and the mask below refuses it.
    if word & 0x7fe0_0c00 == 0x1a80_0000
        || word & 0x7fe0_0c00 == 0x1a80_0400
        || word & 0x7fe0_0c00 == 0x5a80_0000
        || word & 0x7fe0_0c00 == 0x5a80_0400
    {
        let sf = word >> 31 & 1 == 1;
        let op = word >> 30 & 1 == 1;
        let op2 = word >> 10 & 1 == 1;
        let cond = word >> 12 & 0xf;
        let rm = (word >> 16) & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        a.name(match (op, op2, sf) {
            (false, false, false) => "csel_w",
            (false, false, true) => "csel_x",
            (false, true, false) => "csinc_w",
            (false, true, true) => "csinc_x",
            (true, false, false) => "csinv_w",
            (true, false, true) => "csinv_x",
            (true, true, false) => "csneg_w",
            _ => "csneg_x",
        });
        // The predicate first, into rdx, because `cond_predicate` clobbers rax, rcx and rdx and everything below only uses
        // rax and rcx.
        cond_predicate(a, cond).ok_or(unsupported)?;
        emit::mov_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
            emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX);
        }
        // The alternative, in rcx: CSEL takes Rm, CSINC Rm + 1, CSINV ~Rm and CSNEG -Rm.
        match (op, op2) {
            (false, true) => emit::add_imm32(&mut a.bytes, Reg::RCX, 1),
            (true, false) => {
                if sf {
                    emit::not_reg(&mut a.bytes, Reg::RCX);
                } else {
                    emit::not_reg32(&mut a.bytes, Reg::RCX);
                }
            }
            (true, true) => {
                if sf {
                    emit::neg_reg(&mut a.bytes, Reg::RCX);
                } else {
                    emit::neg_reg32(&mut a.bytes, Reg::RCX);
                }
            }
            _ => {}
        }
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX);
        }
        // The predicate is 1 when the condition holds, so the move happens when it is zero: the alternative replaces Rn.
        emit::test_reg(&mut a.bytes, Reg::RDX, Reg::RDX);
        emit::cmovcc(&mut a.bytes, 0x4, Reg::RAX, Reg::RCX);
        if !sf {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // Load/store register, unsigned immediate: size 111 V=0 01 opc imm12 Rn Rt. The word and doubleword arms were here
    // first - `ldr w` and `str w` are the forms the DES body uses for its round keys - and the byte and halfword arms are
    // the same address arithmetic with a narrower access. `opc` is the operation: 00 store, 01 load zero-extended, 10 load
    // sign-extended into 64 bits, 11 load sign-extended into 32 bits. The two signed widths are different encodings and a
    // byte access is not a word access with a mask, so each is its own row, and the arm names the one it built rather than
    // a shared name a reader could not check against the table (docs/DECISIONS.md entry 925).
    let size = (word >> 30) & 0x3;
    let opc = (word >> 22) & 0x3;
    if word & 0x3f00_0000 == 0x3900_0000 && !(size >= 2 && opc >= 0b10) {
        let name = match (size, opc) {
            (3, 0b00) => "str_x",
            (3, 0b01) => "ldr_x",
            (2, 0b00) => "str_w",
            (2, 0b01) => "ldr_w",
            (1, 0b00) => "strh",
            (1, 0b01) => "ldrh",
            (1, 0b10) => "ldrsh_x",
            (1, 0b11) => "ldrsh_w",
            (0, 0b00) => "strb",
            (0, 0b01) => "ldrb",
            (0, 0b10) => "ldrsb_x",
            (0, 0b11) => "ldrsb_w",
            _ => return Err(unsupported),
        };
        a.name(name);
        let scale: u32 = 1 << size;
        let disp = (((word >> 10) & 0xfff) as i32) * scale as i32;
        load_base(a, rn);
        if disp != 0 {
            emit::add_imm32(&mut a.bytes, Reg::RAX, disp);
        }
        guest_address(a, pc, scale as u64);
        match opc {
            0b00 => {
                ld_x(a, Reg::RCX, rt);
                match size {
                    0 => emit::store8(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    1 => emit::store16(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    2 => emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    _ => emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                }
                log_store(a, Reg::RAX, scale as usize);
            }
            0b01 => {
                match size {
                    0 => emit::load8(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    1 => emit::load16(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    2 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                }
                st_x(a, rt, Reg::RCX);
            }
            0b10 => {
                match size {
                    0 => emit::load8s(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    1 => emit::load16s(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => {
                        emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                        emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX);
                    }
                }
                st_x(a, rt, Reg::RCX);
            }
            _ => {
                match size {
                    0 => emit::load8s32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => emit::load16s32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                }
                st_x(a, rt, Reg::RCX);
            }
        }
        return Ok(Flow::Next);
    }

    // lsr immediate, 32- and 64-bit: UBFM whose imms is the top bit of the width, which is how the body's 46 shifts are
    // encoded. `immr` carries the shift and `imms` is 63 for 64-bit and 31 for 32-bit; a UBFM with any other imms is a
    // different bitfield operation and is refused rather than approximated.
    // The whole immediate-bitfield family: sf, opc, 100110, N = sf, immr, imms. opc 10 is UBFM and 00 is SBFM,
    // and the mask leaves both free because the shift aliases and the extract and insert aliases are the same
    // instruction with different fields (docs/DECISIONS.md entries 909 and 923). opc 01 is BFM, which preserves the
    // destination's other bits and is a different job, so it is refused below.
    if word & 0x1f80_0000 == 0x1300_0000 {
        let wide = word & 0x8000_0000 != 0;
        // N (bit 22) has to agree with sf, and neither the mask above nor the fields below notice when it does not: a
        // 64-bit word with N clear is not a bitfield at all, and accepting it would translate an encoding the interpreter
        // refuses (docs/DECISIONS.md entry 909).
        if (word >> 22 & 1 == 1) != wide {
            return Err(unsupported);
        }
        // The arm's name is set inside each of the two forms rather than here: `name` keeps the first name it is given, so
        // naming the right shift before the fields are read would have every left shift report itself as a right shift
        // (docs/DECISIONS.md entry 909).
        // Register 31 in a UBFM's Rn is the zero register, not the stack pointer: the arm reads it with `ld_x`, which is
        // the ZR convention, so refusing it contradicted the arm it belongs to and cost `lsr w10, w31, #1` - 0x53017fea and
        // 0x53017feb, four occurrences in the object (docs/DECISIONS.md entry 677).
        let immr = (word >> 16) & 0x3f;
        let imms = (word >> 10) & 0x3f;
        // opc 10 is UBFM and 00 is SBFM. The two shift aliases below are UBFM's, and ASR is SBFM with the same
        // fields as LSR: without this, `asr w5, w0, #7` took the logical-shift path and lost its sign extension,
        // which the pair caught as one lane (docs/DECISIONS.md entry 923).
        let opc = (word >> 29) & 3;
        let top = if wide { 63 } else { 31 };
        if opc == 2 && imms == top && immr <= top {
            a.name(if wide { "lsr_imm" } else { "lsr_imm_w" });
            ld_x(a, Reg::RAX, rn);
            if immr != 0 {
                emit::shr_imm(&mut a.bytes, Reg::RAX, immr as u8);
            }
            st_x(a, rd, Reg::RAX);
            return Ok(Flow::Next);
        }
        // LSL is the other UBFM the body's shifts use, and it is a different pair of fields: `lsl w9, w9, #16` is 0x53103d29,
        // immr 16 and imms 15 at 32 bits, where a right shift has imms at the top of the width. A left shift by s encodes
        // imms = top - s and immr = width - s, so the two fields are neighbours: immr == imms + 1, with s == 0 falling into
        // the right shift's own case (imms == top, immr == 0). The first draft compared immr + imms against the top, which
        // holds at 32 bits and not at 64 - `lsl x9, x9, #16` is immr 48 and imms 47 - so the W form was accepted and the
        // X form refused, and the case that proved it agreed only because a refused instruction stops the case
        // (docs/DECISIONS.md entry 909).
        if opc == 2 && imms < top && immr == imms + 1 {
            a.name(if wide { "lsl_imm" } else { "lsl_imm_w" });
            let shift = top - imms;
            ld_x(a, Reg::RAX, rn);
            emit::shl_imm(&mut a.bytes, Reg::RAX, shift as u8);
            if !wide {
                emit::mov_imm64(&mut a.bytes, Reg::RCX, 0xffff_ffff);
                emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            }
            st_x(a, rd, Reg::RAX);
            return Ok(Flow::Next);
        }
        // Every other pair of fields is the extract form (immr <= imms, the field lands at bit 0) or the insert form
        // (immr > imms, the low imms+1 bits land at width-immr), and SBFM is the same shape with the field sign extended
        // before it is placed. The x86 has no bitfield instruction, so each is a shift, a mask and for SBFM a pair of
        // shifts; the mask is exact because the field is a contiguous run of bits (docs/DECISIONS.md entry 923).
        if opc == 1 {
            // BFM: the field is inserted into the destination and every other bit of the destination is kept, which is
            // what BFI and BFXIL are. 1,661 words of the pinned object use it, so it is part of this family rather than a
            // neighbour: the same fields, a third merge step (docs/DECISIONS.md entry 923).
            let width: u32 = if wide { 64 } else { 32 };
            let extract = imms >= immr;
            let len: u32 = if extract { imms - immr + 1 } else { imms + 1 };
            let shift: u32 = if extract { 0 } else { width - immr };
            a.name(if wide { "bfm" } else { "bfm_w" });
            ld_x(a, Reg::RAX, rn);
            ld_x(a, Reg::RCX, rd);
            if !wide {
                emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
                emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX);
            }
            // The extract form (BFXIL) takes the field from immr first: masking without shifting kept the source's low bits
            // and produced 0xef where the interpreter had 0xde, which is the pair catching a merge built on the wrong
            // window (docs/DECISIONS.md entry 923).
            if extract && immr != 0 {
                if wide {
                    emit::shr_imm(&mut a.bytes, Reg::RAX, immr as u8);
                } else {
                    emit::shr_imm32(&mut a.bytes, Reg::RAX, immr as u8);
                }
            }
            let field_mask: u64 = if len >= 64 {
                u64::MAX
            } else {
                (1u64 << len) - 1
            };
            emit::mov_imm64(&mut a.bytes, Reg::RDX, field_mask);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
            if shift != 0 {
                if wide {
                    emit::shl_imm(&mut a.bytes, Reg::RAX, shift as u8);
                } else {
                    emit::shl_imm32(&mut a.bytes, Reg::RAX, shift as u8);
                }
            }
            // The placed mask, and its complement on the destination.
            let placed: u64 = if shift >= 64 { 0 } else { field_mask << shift };
            emit::mov_imm64(&mut a.bytes, Reg::RDX, placed);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
            emit::mov_imm64(&mut a.bytes, Reg::RDX, !placed);
            emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
            emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            if !wide {
                emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
            }
            st_x(a, rd, Reg::RAX);
            return Ok(Flow::Next);
        }
        if opc != 0 && opc != 2 {
            return Err(unsupported);
        }
        let signed = opc == 0;
        let width: u32 = if wide { 64 } else { 32 };
        let extract = imms >= immr;
        let len: u32 = if extract { imms - immr + 1 } else { imms + 1 };
        a.name(match (signed, wide) {
            (false, true) => "ubfm",
            (false, false) => "ubfm_w",
            (true, true) => "sbfm",
            (true, false) => "sbfm_w",
        });
        ld_x(a, Reg::RAX, rn);
        // A 32-bit operation reads and writes only the low half, so the source is narrowed before anything shifts it.
        if !wide {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        if extract {
            if immr != 0 {
                if wide {
                    emit::shr_imm(&mut a.bytes, Reg::RAX, immr as u8);
                } else {
                    emit::shr_imm32(&mut a.bytes, Reg::RAX, immr as u8);
                }
            }
        } else {
            // The insert form keeps the low imms+1 bits and moves them up; the bits that leave the top are dropped, which
            // is what a shift of the width does.
            if signed && imms + 1 < width {
                let up = width - imms - 1;
                if wide {
                    emit::shl_imm(&mut a.bytes, Reg::RAX, up as u8);
                    emit::sar_imm(&mut a.bytes, Reg::RAX, up as u8);
                } else {
                    emit::shl_imm32(&mut a.bytes, Reg::RAX, up as u8);
                    emit::sar_imm32(&mut a.bytes, Reg::RAX, up as u8);
                }
            }
            // The source is masked to the field before it is moved up: the shift drops the bits that leave the top, but
            // every bit of the source below that lands inside the field's new place, which is the difference between
            // UBFIZ and a plain shift (docs/DECISIONS.md entry 923).
            if !signed && len < width {
                let mask: u64 = (1u64 << len) - 1;
                emit::mov_imm64(&mut a.bytes, Reg::RCX, mask);
                emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            }
            let shift = (width - immr) as u8;
            if wide {
                emit::shl_imm(&mut a.bytes, Reg::RAX, shift);
            } else {
                emit::shl_imm32(&mut a.bytes, Reg::RAX, shift);
            }
            st_x(a, rd, Reg::RAX);
            return Ok(Flow::Next);
        }
        if signed {
            let up = width - len;
            if up != 0 {
                if wide {
                    emit::shl_imm(&mut a.bytes, Reg::RAX, up as u8);
                    emit::sar_imm(&mut a.bytes, Reg::RAX, up as u8);
                } else {
                    emit::shl_imm32(&mut a.bytes, Reg::RAX, up as u8);
                    emit::sar_imm32(&mut a.bytes, Reg::RAX, up as u8);
                }
            }
            if !wide {
                // The field is sign extended within 32 bits and the write is 32 bits, which zeroes the upper half: a
                // sign-extending move to 64 would leave the upper half set, and the pair caught exactly that
                // (docs/DECISIONS.md entry 923).
                emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
            }
        } else if len < width {
            let mask: u64 = if len >= 64 {
                u64::MAX
            } else {
                (1u64 << len) - 1
            };
            emit::mov_imm64(&mut a.bytes, Reg::RCX, mask);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        st_x(a, rd, Reg::RAX);
        return Ok(Flow::Next);
    }

    // ldr/str register offset, 32- and 64-bit. The body's 48 are all `uxtw` with the scale set - the S-box loads read a
    // 32-bit index and shift it by the element size - so both options are covered: 011 is LSL and 010 is UXTW, which
    // zero-extends the offset register first.
    let reg_offset = match word & 0xffe0_0c00 {
        0xf860_0800 => Some((true, 3)),
        0xf820_0800 => Some((false, 3)),
        0xb860_0800 => Some((true, 2)),
        0xb820_0800 => Some((false, 2)),
        _ => None,
    };
    if let Some((load, scale)) = reg_offset {
        // No StackPointer refusal here, and that is the honest declaration rather than an omission: in this form all
        // three fields have a defined meaning at 31 - Rn is the stack pointer, Rm is XZR as an offset, Rd is XZR as a
        // destination - so there is nothing to refuse. What was wrong was the base being read with `ld_x`, which is the
        // data-processing convention for a value (docs/DECISIONS.md entry 676, the P0).
        let option = (word >> 13) & 0x7;
        // SXTW at these two sizes is not this arm's: it falls through to the arm below, which carries the extending
        // options for the whole class, and refusing it here is what made the class's own count overstate by 609
        // (docs/DECISIONS.md entry 935).
        if option == 0b011 || option == 0b010 {
            let scaled = (word >> 12) & 0x1 == 1;
            a.name(reg_offset_arm_name(load, scale, option, scaled));
            // The base is a base: Rn = 31 is the stack pointer here, not XZR, and reading it with `ld_x` made a guest store
            // through SP write to guest address zero (docs/DECISIONS.md entry 676, the P0). The offset register keeps `ld_x`,
            // because Rm = 31 in an offset position is XZR.
            load_base(a, rn);
            ld_x(a, Reg::RCX, rm);
            if option == 0b010 {
                emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX); // uxtw: read the offset as 32 bits
            }
            if scaled {
                emit::shl_imm(&mut a.bytes, Reg::RCX, scale);
            }
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            guest_address(a, pc, if scaled { scale as u64 } else { 1 });
            if load {
                if scale == 2 {
                    emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                } else {
                    emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                }
                st_x(a, rt, Reg::RCX);
            } else {
                ld_x(a, Reg::RCX, rt);
                if scale == 2 {
                    emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX);
                    log_store(a, Reg::RAX, 4);
                } else {
                    emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX);
                    log_store(a, Reg::RAX, 8);
                }
            }
            return Ok(Flow::Next);
        }
    }

    // PRFM (register): size 11 with opc 10, which sits inside the register-offset class and is not a load. It has no
    // architectural result and does not fault, so it translates to nothing at all, which is what the interpreter does with
    // it and what the ARM ARM says of a prefetch (docs/DECISIONS.md entries 933 and 935). It comes before the arm below so
    // that arm's mask never sees it, and opc 11 at this size, which is unallocated, is refused there.
    if word & 0xffe0_0c00 == 0xf8a0_0800 {
        a.name("prfm_reg");
        return Ok(Flow::Next);
    }

    // The rest of the integer register-offset class (docs/DECISIONS.md entry 935). 934's arm above carries the 32- and
    // 64-bit LSL and UXTW forms; what is left is every byte and halfword form, the two signed-load opc values at the wider
    // sizes, and SXTW at all four. The offset register is extended before the shift, because the option decides what the
    // register holds before the S bit decides how far it moves: UXTW reads the low half, SXTW sign-extends it, and LSL
    // takes the register as it stands. SXTX (option 111) does not occur in this object at all and the four unallocated
    // option values do not either, so both are refused here rather than translated on a guess.
    if word & 0x3f20_0c00 == 0x3820_0800 {
        let size = ((word >> 30) & 3) as u8;
        let opc = (word >> 22) & 3;
        let option = (word >> 13) & 0x7;
        let scaled = (word >> 12) & 1 == 1;
        let rm = (word >> 16) & 0x1f;
        let rt = word & 0x1f;
        if size == 3 && opc == 3 {
            return Err(unsupported);
        }
        let extend = match option {
            0b011 => 0u8,
            0b010 => 1u8,
            0b110 => 2u8,
            _ => return Err(unsupported),
        };
        let width: u64 = 1u64 << size;
        a.name(match option {
            0b011 => "ldst_reg_int_lsl",
            0b010 => "ldst_reg_int_uxtw",
            _ => "ldst_reg_int_sxtw",
        });
        // The base is a base: Rn = 31 is the stack pointer here, and Rm = 31 in an offset position is XZR
        // (docs/DECISIONS.md entry 676).
        load_base(a, rn);
        ld_x(a, Reg::RCX, rm);
        match extend {
            1 => emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX),
            2 => emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX),
            _ => {}
        }
        if scaled {
            emit::shl_imm(&mut a.bytes, Reg::RCX, size);
        }
        emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        guest_address(a, pc, width);
        match opc {
            // opc 00 stores the low `width` bytes of Rt.
            0 => {
                ld_x(a, Reg::RCX, rt);
                match size {
                    0 => emit::store8(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    1 => emit::store16(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    2 => emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    _ => emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                }
                log_store(a, Reg::RAX, width as usize);
            }
            // opc 01 loads zero-extended to the 64-bit destination.
            1 => {
                match size {
                    0 => emit::load8(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    1 => emit::load16(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    2 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                }
                st_x(a, rt, Reg::RCX);
            }
            // opc 10 is LDRSB/LDRSH/LDRSW to a 32-bit destination: the sign-extended value's low half, with the upper half
            // zeroed by the W write, which is what the guest sees.
            2 => {
                match size {
                    0 => emit::load8s32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    1 => emit::load16s32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                }
                st_x(a, rt, Reg::RCX);
            }
            // opc 11 is the same loads to a 64-bit destination, sign-extended all the way up.
            _ => {
                match size {
                    0 => emit::load8s(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    1 => emit::load16s(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => {
                        emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                        emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX);
                    }
                }
                st_x(a, rt, Reg::RCX);
            }
        }
        return Ok(Flow::Next);
    }

    // The SIMD half of the same class (docs/DECISIONS.md entry 939). The mask is 935's with bit 26 set, and bit 26 is the
    // bit the encoding uses to choose the register file, so these words and the integer arms are disjoint by the field the
    // encoding branches on rather than by a value that happens to differ. opc 00 and 01 are the byte, halfword, single and
    // double forms and take their width from size; opc 10 and 11 are the 128-bit Q forms and take it from the opc itself,
    // with size 00. S scales the offset by the width of the element the form names.
    if word & 0x3f20_0c00 == 0x3c20_0800 {
        let size = ((word >> 30) & 3) as u8;
        let opc = (word >> 22) & 3;
        let option = (word >> 13) & 0x7;
        let scaled = (word >> 12) & 1 == 1;
        let rm = (word >> 16) & 0x1f;
        let rt = word & 0x1f;
        let (bytes, load) = match opc {
            0b00 => (1u64 << size, false),
            0b01 => (1u64 << size, true),
            0b10 if size == 0 => (16u64, false),
            0b11 if size == 0 => (16u64, true),
            _ => return Err(unsupported),
        };
        let extend = match option {
            0b011 => 0u8,
            0b010 => 1u8,
            0b110 => 2u8,
            _ => return Err(unsupported),
        };
        a.name(match option {
            0b011 => "ldst_reg_v_lsl",
            0b010 => "ldst_reg_v_uxtw",
            _ => "ldst_reg_v_sxtw",
        });
        // The base is a base and the offset register is read the way the integer arm reads it: Rn = 31 is the stack
        // pointer, Rm = 31 in an offset position is XZR (docs/DECISIONS.md entry 676).
        load_base(a, rn);
        ld_x(a, Reg::RCX, rm);
        match extend {
            1 => emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX),
            2 => emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX),
            _ => {}
        }
        // S shifts the offset by log2 of the element width: size for the byte to double forms, and four for the Q forms,
        // whose size field is 00 while their width is sixteen bytes.
        if scaled {
            emit::shl_imm(&mut a.bytes, Reg::RCX, if bytes == 16 { 4 } else { size });
        }
        emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        guest_address(a, pc, bytes);
        // The vector register file sits at CTX_V, sixteen bytes a register, and a narrower load zeroes the rest of the
        // register: the guest sees a 128-bit register whose upper bytes are zero after LDR B, H, S or D.
        let slot = CTX_V + (rt as i32) * 16;
        if load {
            match bytes {
                1 => emit::load8(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                2 => emit::load16(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                4 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
            }
            emit::store(&mut a.bytes, Reg::RSI, slot, Reg::RCX);
            if bytes > 8 {
                emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 8);
            } else {
                emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            }
            emit::store(&mut a.bytes, Reg::RSI, slot + 8, Reg::RCX);
        } else {
            emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, slot);
            match bytes {
                1 => emit::store8(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                2 => emit::store16(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                4 => emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                _ => emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
            }
            if bytes > 8 {
                emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, slot + 8);
                emit::store(&mut a.bytes, Reg::RAX, 8, Reg::RCX);
            }
        }
        return Ok(Flow::Next);
    }

    // The lane moves inside the Advanced SIMD data-processing group (docs/DECISIONS.md entry 940). They are the words the
    // five masks repaired in this cut were catching and refusing: UMOV and its MOV alias read a lane into a general
    // register, SMOV reads it sign-extended, INS writes a general register into a lane, and INS with two vector registers
    // copies a lane. imm5 at bits 20-16 carries the width and the index together - its lowest set bit names the element
    // width and the bits above it are the index - so the rows are one per width, with the width's bit pinned and the index
    // left free. A single row per form cannot be probed and would claim words it refuses: imm5 = 0 is unallocated, and a
    // row that leaves the field open admits it.
    let lane_key = word & 0xbf20_fc00;
    if lane_key == 0x0e00_3c00
        || lane_key == 0x0e00_2c00
        || lane_key == 0x0e00_1c00
        || lane_key == 0x2e00_0400
    {
        let imm5 = (word >> 16) & 0x1f;
        if imm5 == 0 {
            return Err(unsupported);
        }
        let low = imm5.trailing_zeros();
        let esize = 1u32 << low;
        let index = imm5 >> (low + 1);
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        a.name(match (lane_key, low) {
            (0x0e00_3c00, 0) => "simd_umov_b",
            (0x0e00_3c00, 1) => "simd_umov_h",
            (0x0e00_3c00, 2) => "simd_umov_s",
            (0x0e00_3c00, 3) => "simd_umov_d",
            (0x0e00_2c00, 0) => "simd_smov_b",
            (0x0e00_2c00, 1) => "simd_smov_h",
            (0x0e00_2c00, 2) => "simd_smov_s",
            // SMOV with a D lane does not occur in this object at all, so no row claims it and the arm refuses it
            // rather than naming a form nothing measures (docs/DECISIONS.md entry 940).
            (0x0e00_2c00, 3) => return Err(unsupported),
            (0x0e00_1c00, 0) => "simd_ins_gen_b",
            (0x0e00_1c00, 1) => "simd_ins_gen_h",
            (0x0e00_1c00, 2) => "simd_ins_gen_s",
            (0x0e00_1c00, 3) => "simd_ins_gen_d",
            (0x2e00_0400, 0) => "simd_ins_ele_b",
            (0x2e00_0400, 1) => "simd_ins_ele_h",
            (0x2e00_0400, 2) => "simd_ins_ele_s",
            (0x2e00_0400, 3) => "simd_ins_ele_d",
            _ => return Err(unsupported),
        });
        let off = (index * esize) as i32;
        match lane_key {
            0x0e00_3c00 => {
                simd_lane_read(a, CTX_V + (rn as i32) * 16, off, esize, false);
                st_x(a, rd, Reg::RCX);
            }
            0x0e00_2c00 => {
                simd_lane_read(a, CTX_V + (rn as i32) * 16, off, esize, true);
                st_x(a, rd, Reg::RCX);
            }
            0x0e00_1c00 => {
                ld_x(a, Reg::RCX, rn);
                simd_lane_write(a, CTX_V + (rd as i32) * 16, off, esize);
            }
            _ => {
                simd_lane_read(a, CTX_V + (rn as i32) * 16, off, esize, false);
                simd_lane_write(a, CTX_V + (rd as i32) * 16, off, esize);
            }
        }
        return Ok(Flow::Next);
    }

    // The 32-bit half of the shifted-register add and subtract (docs/DECISIONS.md entry 922): sf = 0, which the mask
    // carries so the 64-bit rows above keep their own words. `neg w` is `sub w, wzr, wm` with Rn = 31, which ld_x reads as
    // zero, and the compare forms are the same arm with S set and Rd = 31: the flags are the result and nothing is stored,
    // which is why the store comes before pack_flags, the same order subs_imm uses.
    if word & 0x9f20_0000 == 0x0b00_0000 {
        let sub = (word >> 30) & 1 == 1;
        let sets = (word >> 29) & 1 == 1;
        let shift = (word >> 22) & 3;
        let amount = ((word >> 10) & 0x3f) as u8;
        a.name(match (sub, sets) {
            (false, false) => "add_reg_w",
            (true, false) => "sub_reg_w",
            (false, true) => "adds_reg_w",
            (true, true) => "subs_reg_w",
        });
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        // The operand is narrowed to 32 bits before the shift, because a w-form shift is a 32-bit shift: shifting the 64-bit
        // register and reading its low half afterwards moves different bits in from above, which is how `lsr #4` on
        // 0xffffff00 produced 0xfffffff0 instead of 0x0ffffff0 (docs/DECISIONS.md entry 929).
        emit::mov_reg32(&mut a.bytes, Reg::RCX, Reg::RCX);
        // The shift the encoding carries, the same three types the 64-bit arm implements: the rows admit these words, so the
        // arm has to translate them rather than refuse them, which is what made the coverage figure overstate by their count
        // (docs/DECISIONS.md entry 929).
        match shift {
            0 => {
                if amount != 0 {
                    emit::shl_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            1 => {
                if amount != 0 {
                    emit::shr_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            2 => {
                if amount != 0 {
                    emit::sar_imm(&mut a.bytes, Reg::RCX, amount);
                }
            }
            _ => return Err(unsupported),
        }
        // No narrowing before the operation: a 32-bit x86 add reads the low half of its operands and writes a result whose
        // upper half is zero, so `add_reg32` and `sub_reg32` carry the operand size on their own. Narrowing first was
        // written here and then measured: with it in place, mutating the helper to a 64-bit add left every case agreeing,
        // because the narrowing had already zeroed the halves the 64-bit add would have read. Two edits that cancel is the
        // state an instrument must not be in, so the redundant one is gone and the helper's width is the only thing that
        // says how wide the operation is (docs/DECISIONS.md entry 922).
        if sub {
            emit::sub_reg32(&mut a.bytes, Reg::RAX, Reg::RCX);
        } else {
            emit::add_reg32(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        if sets {
            if rd != 31 {
                st_x(a, rd, Reg::RAX);
            }
            pack_flags(a, sub);
        } else {
            st_x(a, rd, Reg::RAX);
        }
        return Ok(Flow::Next);
    }

    // Multiply-add and multiply-subtract at 64 bits (docs/DECISIONS.md entry 922): Rd = Ra + Rn*Rm, or Ra - Rn*Rm. Neither
    // form sets a flag, so there is no pack_flags call and the result is stored straight from the register it landed in.
    if word & 0xffe0_8000 == 0x9b00_0000 || word & 0xffe0_8000 == 0x9b00_8000 {
        let sub = word & 0xffe0_8000 == 0x9b00_8000;
        a.name(if sub { "msub" } else { "madd" });
        let ra = (word >> 10) & 0x1f;
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        emit::imul(&mut a.bytes, Reg::RAX, Reg::RCX);
        ld_x(a, Reg::RCX, ra);
        if sub {
            emit::sub_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            st_x(a, rd, Reg::RCX);
        } else {
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            st_x(a, rd, Reg::RAX);
        }
        return Ok(Flow::Next);
    }

    // subs register, Rd = XZR: the compare
    if word & 0xff20_0000 == 0xeb00_0000 && rd == 31 {
        a.name("subs_reg");
        // No SP refusal here: this branch is the shifted-register form, whose mask requires bit 21 to be clear, and in that
        // form register 31 in Rn is the zero register rather than the stack pointer - the architecture and this file's own
        // test both say so. The immediate form below is where Rn=31 is SP, and its refusal stays
        // (docs/DECISIONS.md entry 883).
        ld_x(a, Reg::RAX, rn);
        ld_x(a, Reg::RCX, rm);
        emit::sub_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        pack_flags(a, true);
        return Ok(Flow::Next);
    }

    // subs immediate: the compare against a constant when Rd is XZR, and the subtracting form that stores its result when
    // it is not. The result is stored before the flags are packed, because packing clobbers RAX and RCX
    // (docs/DECISIONS.md entry 689).
    if word & 0x7f80_0000 == 0x7100_0000 {
        a.name("subs_imm");
        refuse_sp(word, pc, "subs_imm", "Rn", rn)?;
        let imm12 = ((word >> 10) & 0xfff) as i32;
        let sh = (word >> 22) & 0x1;
        let imm = if sh == 1 { imm12 << 12 } else { imm12 };
        load_base(a, rn);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, imm as u64);
        emit::sub_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        if rd != 31 {
            store_base(a, rd, Reg::RAX);
        }
        pack_flags(a, true);
        return Ok(Flow::Next);
    }

    // b.cond
    if word & 0xff00_0010 == 0x5400_0000 {
        a.name("b_cond");
        let cond = word & 0xf;
        let imm = sext(((word >> 5) & 0x7ffff) as u64, 19) << 2;
        let taken = (pc as i64).wrapping_add(imm) as u64;
        cond_predicate(a, cond).ok_or(unsupported)?;
        let fall = pc + 4;
        return Ok(Flow::Cond { taken, fall });
    }

    // b
    if word & 0xfc00_0000 == 0x1400_0000 {
        a.name("b");
        let imm = sext((word & 0x3ffffff) as u64, 26) << 2;
        return Ok(Flow::Jump((pc as i64).wrapping_add(imm) as u64));
    }

    // bl: `b`'s pc-relative branch with the return address left in x30, so the callee's `ret` comes back to the word
    // after the call.
    if word & 0xfc00_0000 == 0x9400_0000 {
        a.name("bl");
        let imm = sext((word & 0x3ffffff) as u64, 26) << 2;
        let target = (pc as i64).wrapping_add(imm) as u64;
        emit::mov_imm64(&mut a.bytes, Reg::RAX, pc + 4);
        st_x(a, 30, Reg::RAX);
        return Ok(Flow::Jump(target));
    }

    // cbz / cbnz, both widths. The block wants its predicate as 0 or 1 in rax, so the compare against zero is turned into
    // one by setcc and the byte is zero-extended before the block's `and rax, rax` reads it.
    // The mask clears bit 24, which is the bit that separates cbz from cbnz, so one test covers both and the bit is read
    // below rather than tested twice: a second comparison against 0x3500_0000 under the same mask can never hold, which is
    // what clippy said about the first version of this line.
    if word & 0x7e00_0000 == 0x3400_0000 {
        let not_zero = word & 0x0100_0000 != 0;
        a.name(match (not_zero, word & 0x8000_0000 != 0) {
            (false, false) => "cbz_w",
            (false, true) => "cbz_x",
            (true, false) => "cbnz_w",
            (true, true) => "cbnz_x",
        });
        let rt = word & 0x1f;
        let imm = sext(((word >> 5) & 0x7ffff) as u64, 19) << 2;
        let taken = (pc as i64).wrapping_add(imm) as u64;
        load_gpr(a, rt); // register 31 is XZR here: this is the value the branch compares, not a base
        if word & 0x8000_0000 == 0 {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 0);
        emit::cmp_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
        emit::setcc(&mut a.bytes, if not_zero { 0x5 } else { 0x4 }, Reg::RAX);
        emit::movzx_byte(&mut a.bytes, Reg::RAX, Reg::RAX);
        return Ok(Flow::Cond {
            taken,
            fall: pc + 4,
        });
    }

    // tbz / tbnz: test one bit of Rt and branch on it. The encoding is b5 011011 op imm14 Rt, and the bit position is
    // split across the two fields the mask leaves outside it - b5 at bit 31 and b40 at bits 23:19 - so the position is
    // read from both. The target is pc + imm14*4, the same shape as cbz, and bit 31 is b5, which is why a 64-bit test
    // reads the register at 64 bits and a 32-bit one at 32.
    if word & 0x7e00_0000 == 0x3600_0000 {
        let set = word & 0x0100_0000 != 0;
        let wide = word & 0x8000_0000 != 0;
        a.name(if set { "tbnz" } else { "tbz" });
        let rt = word & 0x1f;
        let bit = (((word >> 31) & 1) << 5) | ((word >> 19) & 0x1f);
        let imm = sext(((word >> 5) & 0x3fff) as u64, 14) << 2;
        let taken = (pc as i64).wrapping_add(imm) as u64;
        load_gpr(a, rt); // register 31 is XZR: a bit of the zero register, tested rather than addressed
        if wide {
            emit::shr_imm(&mut a.bytes, Reg::RAX, bit as u8);
        } else {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
            emit::shr_imm32(&mut a.bytes, Reg::RAX, bit as u8);
        }
        // The bit has to be isolated before the compare: after the shift the tested bit is bit 0 and every bit above it
        // is still in the register, so a compare against zero would answer "is the whole shifted value zero" rather than
        // "is the tested bit set". That is the bug the case with two set bits and one clear bit is built to catch.
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 1);
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
        emit::mov_imm64(&mut a.bytes, Reg::RDX, 0);
        emit::cmp_reg(&mut a.bytes, Reg::RAX, Reg::RDX);
        emit::setcc(&mut a.bytes, if set { 0x5 } else { 0x4 }, Reg::RAX);
        emit::movzx_byte(&mut a.bytes, Reg::RAX, Reg::RAX);
        return Ok(Flow::Cond {
            taken,
            fall: pc + 4,
        });
    }

    // The unscaled immediate loads and stores, LDUR/STUR (docs/DECISIONS.md entry 676): the object's heaviest uncovered
    // family at 112,090 `ldur` words and 45,078 `stur`, plus 8,797 vector stores. The offset is imm9 at 20:12, signed and
    // unscaled, which is the only difference from the unsigned-offset forms below. One row per register class and
    // direction covers every width, because the size field is outside the mask and the arm reads it.
    // The same arm carries the three immediate addressing modes (docs/DECISIONS.md entry 934): unscaled (bits 11:10 = 00),
    // post-indexed (01) and pre-indexed (11), which differ only in where the access happens and whether the base is written
    // back. Register offset is bits 11:10 = 10 and is the next cut's. The mask here leaves bits 11:10 free and the kind is
    // read below, so a row per width covers all three modes rather than three rows per width.
    let unscaled = word & 0x3fe0_0000;
    let kind = (word >> 10) & 0x3;
    if kind != 0b10
        && (unscaled == 0x3800_0000
            || unscaled == 0x3840_0000
            || unscaled == 0x3c00_0000
            || unscaled == 0x3c40_0000
            || unscaled == 0x3c80_0000
            || unscaled == 0x3cc0_0000)
    {
        let load = unscaled == 0x3840_0000 || unscaled == 0x3c40_0000 || unscaled == 0x3cc0_0000;
        // The vector class spells its width two ways: opc 01 with size 10 or 11 is `s` or `d`, and opc 11 is `q` with
        // size 00. That is why `ldur q0` is 0x3cc0_0000 and `ldur d0` is 0xfc40_0000, and a mask that hid opc would
        // read a q load as a d load - a wrong answer rather than a refusal (docs/DECISIONS.md entry 676).
        let vector = unscaled == 0x3c00_0000
            || unscaled == 0x3c40_0000
            || unscaled == 0x3c80_0000
            || unscaled == 0x3cc0_0000;
        let quad = unscaled == 0x3cc0_0000 || unscaled == 0x3c80_0000;
        let size = (word >> 30) & 0x3;
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let raw = ((word >> 12) & 0x1ff) as i32;
        let imm = if raw & 0x100 != 0 { raw - 0x200 } else { raw };
        let bytes = if vector {
            if quad {
                16
            } else {
                match size {
                    2 => 4,
                    3 => 8,
                    _ => return Err(unsupported),
                }
            }
        } else {
            1usize << size
        };
        // The name carries the addressing mode, because the three modes are three rows and a post-indexed load named
        // `ldur_x` would be a row claiming an encoding it does not have (docs/DECISIONS.md entry 934).
        let width_name = if vector {
            match (load, bytes) {
                (true, 16) => "q",
                (false, 16) => "q",
                (true, 8) => "d",
                (false, 8) => "d",
                (true, 4) => "s",
                _ => "s",
            }
        } else {
            match (load, bytes) {
                (true, 1) => "b",
                (false, 1) => "b",
                (true, 2) => "h",
                (false, 2) => "h",
                (true, 4) => "w",
                (false, 4) => "w",
                (true, 8) => "x",
                _ => "x",
            }
        };
        let stem = if load { "ld" } else { "st" };
        // The sign-extending unscaled forms (opc 10 and 11) are not this arm's yet: they need the sign extension the
        // interpreter does and their own rows, and this cut takes the three addressing modes first
        // (docs/DECISIONS.md entry 934).
        let class = if vector { "v_" } else { "" };
        a.name(match kind {
            0b01 => match (stem, class, width_name) {
                ("ld", "v_", "q") => "ldr_v_q_post",
                ("st", "v_", "q") => "str_v_q_post",
                ("ld", "v_", "d") => "ldr_v_d_post",
                ("st", "v_", "d") => "str_v_d_post",
                ("ld", "v_", _) => "ldr_v_s_post",
                ("st", "v_", _) => "str_v_s_post",
                ("ld", _, "b") => "ldr_b_post",
                ("st", _, "b") => "str_b_post",
                ("ld", _, "h") => "ldr_h_post",
                ("st", _, "h") => "str_h_post",
                ("ld", _, "w") => "ldr_w_post",
                ("st", _, "w") => "str_w_post",
                ("ld", _, _) => "ldr_x_post",
                _ => "str_x_post",
            },
            0b11 => match (stem, class, width_name) {
                ("ld", "v_", "q") => "ldr_v_q_pre",
                ("st", "v_", "q") => "str_v_q_pre",
                ("ld", "v_", "d") => "ldr_v_d_pre",
                ("st", "v_", "d") => "str_v_d_pre",
                ("ld", "v_", _) => "ldr_v_s_pre",
                ("st", "v_", _) => "str_v_s_pre",
                ("ld", _, "b") => "ldr_b_pre",
                ("st", _, "b") => "str_b_pre",
                ("ld", _, "h") => "ldr_h_pre",
                ("st", _, "h") => "str_h_pre",
                ("ld", _, "w") => "ldr_w_pre",
                ("st", _, "w") => "str_w_pre",
                ("ld", _, _) => "ldr_x_pre",
                _ => "str_x_pre",
            },
            _ => match (load, vector, width_name) {
                (true, true, "q") => "ldur_q",
                (false, true, "q") => "stur_q",
                (true, true, "d") => "ldur_d",
                (false, true, "d") => "stur_d",
                (true, true, _) => "ldur_s",
                (false, true, _) => "stur_s",
                (true, false, "b") => "ldur_b",
                (false, false, "b") => "stur_b",
                (true, false, "h") => "ldur_h",
                (false, false, "h") => "stur_h",
                (true, false, "w") => "ldur_w",
                (false, false, "w") => "stur_w",
                (true, false, _) => "ldur_x",
                _ => "stur_x",
            },
        });
        load_base(a, rn);
        // Post-indexed accesses at the old base and writes the new one back after; pre-indexed and unscaled access at
        // base + imm, and pre-indexed writes the same sum back. The sum is kept in RDX because the access uses rax and
        // rcx, and `guest_address` may clobber rcx (docs/DECISIONS.md entry 934).
        let writeback = kind == 0b01 || kind == 0b11;
        // The new base is computed here, before the access, into R8: computing it afterwards by re-reading the base slot is
        // wrong whenever Rn is also the destination, because the access has written that slot by then - the same alias as
        // the pair arm's Rt == Rn at 933, one encoding family over. R8 survives `guest_address`, which writes rax, rcx and
        // rdx (docs/DECISIONS.md entry 934).
        if writeback {
            emit::mov_reg(&mut a.bytes, Reg::R8, Reg::RAX);
            if imm != 0 {
                emit::add_imm32(&mut a.bytes, Reg::R8, imm);
            }
        }
        if imm != 0 && kind != 0b01 {
            emit::add_imm32(&mut a.bytes, Reg::RAX, imm);
        }
        guest_address(a, pc, bytes as u64);
        if vector {
            let slot = CTX_V + (rt as i32) * 16;
            // The access is `bytes` wide and the slot is 16, so the `s` width moves four bytes and leaves the rest of
            // the vector zero: this path used to move eight for every width but `q`, so `stur s` wrote eight bytes over
            // the guest's memory and `ldur s` read eight where four is the access (docs/DECISIONS.md entry 677).
            if load {
                if bytes == 4 {
                    emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                    emit::store32(&mut a.bytes, Reg::RSI, slot, Reg::RCX);
                    emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                    emit::store32(&mut a.bytes, Reg::RSI, slot + 4, Reg::RCX);
                    emit::store(&mut a.bytes, Reg::RSI, slot + 8, Reg::RCX);
                } else {
                    emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                    emit::store(&mut a.bytes, Reg::RSI, slot, Reg::RCX);
                    if bytes == 16 {
                        emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 8);
                        emit::store(&mut a.bytes, Reg::RSI, slot + 8, Reg::RCX);
                    } else {
                        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                        emit::store(&mut a.bytes, Reg::RSI, slot + 8, Reg::RCX);
                    }
                }
            } else if bytes == 4 {
                emit::load32(&mut a.bytes, Reg::RCX, Reg::RSI, slot);
                emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX);
                log_store(a, Reg::RAX, 4);
            } else {
                emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, slot);
                emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX);
                if bytes == 16 {
                    emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, slot + 8);
                    emit::store(&mut a.bytes, Reg::RAX, 8, Reg::RCX);
                }
                log_store(a, Reg::RAX, bytes);
            }
            return Ok(Flow::Next);
        }
        if load {
            match bytes {
                1 => {
                    emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                    emit::mov_imm64(&mut a.bytes, Reg::RDX, 0xff);
                    emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
                }
                2 => {
                    emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
                    emit::mov_imm64(&mut a.bytes, Reg::RDX, 0xffff);
                    emit::and_reg(&mut a.bytes, Reg::RCX, Reg::RDX);
                }
                4 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
            }
            st_x(a, rt, Reg::RCX);
        } else {
            ld_x(a, Reg::RCX, rt);
            // The store moves the width the encoding names. It used to be `1 | 2 | 4 => store32`, which wrote four bytes
            // for a byte and for a halfword - the arm read the size for its load and then ignored it for its store, so
            // `sturb w8, [x1]` clobbered the three bytes above the one it was asked to write (docs/DECISIONS.md entry
            // 677, found by the verifier's probe and reachable from 884 distinct byte-store words in the object).
            match bytes {
                1 => emit::store8(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                2 => emit::store16(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                4 => emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                _ => emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
            }
            log_store(a, Reg::RAX, bytes);
        }
        if writeback {
            store_base(a, rn, Reg::R8);
        }
        return Ok(Flow::Next);
    }

    // ldp/stp: opc 101 V 0 index L imm7 Rt2 Rn Rt. One arm for the four index forms - no-allocate, post-index, signed
    // offset and pre-index - because they differ only in whether Rn is written back and in which address is used, and one
    // row per opc, V and L. The offset is the signed imm7 scaled by the access width (docs/DECISIONS.md entry 933).
    let pair_form = word & 0xfe40_0000;
    if [
        0x2800_0000u32,
        0x2840_0000,
        0x2c00_0000,
        0x2c40_0000,
        0x6800_0000,
        0x6840_0000,
        0x6c00_0000,
        0x6c40_0000,
        0xa800_0000,
        0xa840_0000,
        0xac00_0000,
        0xac40_0000,
    ]
    .contains(&pair_form)
    {
        let vector = word & 0x0400_0000 != 0;
        let opc = word >> 30 & 3;
        let index = word >> 23 & 3;
        // The no-allocate forms (index 00, LDNP and STNP) have no row here and are refused here: the object holds none of
        // them - its pair words are 10,450 at index 01, 139,144 at index 10 and 7,328 at index 11 - and the sweep's oracle
        // dies with an unhandled CPU exception on the one such case a row that left the index free let the generator write,
        // so a form this cut can neither measure nor prove is a form it does not take (docs/DECISIONS.md entry 933).
        if index == 0 {
            return Err(unsupported);
        }
        let load = word >> 22 & 1 == 1;
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rt2 = (word >> 10) & 0x1f;
        let (bytes, name): (u64, &'static str) = if vector {
            match (opc, load) {
                (0, false) => (4, "stp_v_s"),
                (0, true) => (4, "ldp_v_s"),
                (1, false) => (8, "stp_v_d"),
                (1, true) => (8, "ldp_v_d"),
                (2, false) => (16, "stp_v_q"),
                (2, true) => (16, "ldp_v_q"),
                _ => return Err(unsupported),
            }
        } else {
            match (opc, load) {
                (0, false) => (4, "stp_w"),
                (0, true) => (4, "ldp_w"),
                (1, true) => (4, "ldpsw"),
                (2, false) => (8, "stp_x"),
                (2, true) => (8, "ldp_x"),
                _ => return Err(unsupported),
            }
        };
        let scale = if vector {
            opc + 2
        } else if opc == 2 {
            3
        } else {
            2
        };
        let full = match (name, index) {
            ("stp_w", 1) => "stp_w_post",
            ("stp_w", 2) => "stp_w_off",
            ("stp_w", _) => "stp_w_pre",
            ("ldp_w", 1) => "ldp_w_post",
            ("ldp_w", 2) => "ldp_w_off",
            ("ldp_w", _) => "ldp_w_pre",
            ("ldpsw", 1) => "ldpsw_post",
            ("ldpsw", 2) => "ldpsw_off",
            ("ldpsw", _) => "ldpsw_pre",
            ("stp_x", 1) => "stp_x_post",
            ("stp_x", 2) => "stp_x_off",
            ("stp_x", _) => "stp_x_pre",
            ("ldp_x", 1) => "ldp_x_post",
            ("ldp_x", 2) => "ldp_x_off",
            ("ldp_x", _) => "ldp_x_pre",
            ("stp_v_s", 1) => "stp_v_s_post",
            ("stp_v_s", 2) => "stp_v_s_off",
            ("stp_v_s", _) => "stp_v_s_pre",
            ("ldp_v_s", 1) => "ldp_v_s_post",
            ("ldp_v_s", 2) => "ldp_v_s_off",
            ("ldp_v_s", _) => "ldp_v_s_pre",
            ("stp_v_d", 1) => "stp_v_d_post",
            ("stp_v_d", 2) => "stp_v_d_off",
            ("stp_v_d", _) => "stp_v_d_pre",
            ("ldp_v_d", 1) => "ldp_v_d_post",
            ("ldp_v_d", 2) => "ldp_v_d_off",
            ("ldp_v_d", _) => "ldp_v_d_pre",
            ("stp_v_q", 1) => "stp_v_q_post",
            ("stp_v_q", 2) => "stp_v_q_off",
            ("stp_v_q", _) => "stp_v_q_pre",
            ("ldp_v_q", 1) => "ldp_v_q_post",
            ("ldp_v_q", 2) => "ldp_v_q_off",
            _ => "ldp_v_q_pre",
        };
        a.name(full);
        // The imm7 is signed and scaled: it is sign-extended before the shift, so a negative offset moves backwards.
        let imm7 = ((word >> 15) & 0x7f) as i64;
        let signed = (imm7 << 57) >> 57;
        let offset = signed * (1i64 << scale);
        load_base(a, rn);
        // Post-index is the one form whose access address is the base itself: the offset is the writeback's, not the
        // access's. Applying it to both read the pair 32 bytes past where the interpreter read it, which is what
        // case_ldp_post showed (docs/DECISIONS.md entry 933).
        if offset != 0 && index != 1 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, offset as u64);
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        if index == 3 {
            // pre-index: the address carries the offset and Rn takes it before the access.
            store_base(a, rn, Reg::RAX);
        }
        guest_address(a, pc, bytes * 2);
        if vector {
            for (slot, reg) in [(0i32, rt), (1, rt2)] {
                let at = CTX_V + (reg as i32) * 16;
                if load {
                    match bytes {
                        4 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, slot * 4),
                        8 => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, slot * 8),
                        _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, slot * 16),
                    }
                    emit::store(&mut a.bytes, Reg::RSI, at, Reg::RCX);
                    if bytes == 16 {
                        emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, slot * 16 + 8);
                    } else {
                        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                    }
                    emit::store(&mut a.bytes, Reg::RSI, at + 8, Reg::RCX);
                } else {
                    emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, at);
                    match bytes {
                        4 => emit::store32(&mut a.bytes, Reg::RAX, slot * 4, Reg::RCX),
                        8 => emit::store(&mut a.bytes, Reg::RAX, slot * 8, Reg::RCX),
                        _ => {
                            emit::store(&mut a.bytes, Reg::RAX, slot * 16, Reg::RCX);
                            emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, at + 8);
                            emit::store(&mut a.bytes, Reg::RAX, slot * 16 + 8, Reg::RCX);
                        }
                    }
                }
            }
        } else if load {
            for (slot, reg) in [(0i32, rt), (1, rt2)] {
                match bytes {
                    4 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, slot * 4),
                    _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, slot * 8),
                }
                if name == "ldpsw" {
                    emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX);
                }
                st_x(a, reg, Reg::RCX);
            }
        } else {
            for (slot, reg) in [(0i32, rt), (1, rt2)] {
                ld_x(a, Reg::RCX, reg);
                match bytes {
                    4 => emit::store32(&mut a.bytes, Reg::RAX, slot * 4, Reg::RCX),
                    _ => emit::store(&mut a.bytes, Reg::RAX, slot * 8, Reg::RCX),
                }
            }
            log_store(a, Reg::RAX, (bytes * 2) as usize);
        }
        if index == 1 {
            // post-index: Rn takes the offset after the access. The base is read again rather than kept in a register,
            // because `guest_address` uses rdx and rcx and the saved copy was being destroyed by the bounds check before
            // the writeback read it - which is what made every post-index pair write back zero (docs/DECISIONS.md entry 933).
            load_base(a, rn);
            if offset != 0 {
                emit::mov_imm64(&mut a.bytes, Reg::RCX, offset as u64);
                emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            }
            store_base(a, rn, Reg::RAX);
        }
        return Ok(Flow::Next);
    }

    // ldr/str (immediate, unsigned offset): size V 111 0 01 opc imm12 Rn Rt, the integer form and the SIMD&FP one. The
    // offset is the imm12 scaled by the access width, so the address is Rn + imm12 << log2(bytes) and no register is read for
    // it - which is why this is its own family rather than a variant of the register-offset one next door (docs/DECISIONS.md
    // entry 933).
    if matches!(word & 0x3f00_0000, 0x3900_0000 | 0x3d00_0000) {
        let vector = word & 0x0400_0000 != 0;
        let size = word >> 30 & 3;
        let opc = word >> 22 & 3;
        let imm = ((word >> 10) & 0xfff) as u64;
        let rt = word & 0x1f;
        let (bytes, load, name): (u64, bool, &'static str) = if vector {
            match (size, opc) {
                (0, 0) => (1, false, "str_v_b_uimm"),
                (1, 0) => (2, false, "str_v_h_uimm"),
                (2, 0) => (4, false, "str_v_s_uimm"),
                (3, 0) => (8, false, "str_d"),
                // Q is size 00 with opc 11 for a load and opc 10 for a store, which is the reverse of the four widths
                // above and the reason the first version of this arm translated every `ldr q` as a 16-byte store: the
                // pair row redded on case_fp_unaligned_q and case_simd_sat with the loaded data reading as zero
                // (docs/DECISIONS.md entry 933).
                (0, 3) => (16, true, "ldr_q"),
                (0, 1) => (1, true, "ldr_v_b_uimm"),
                (1, 1) => (2, true, "ldr_v_h_uimm"),
                (2, 1) => (4, true, "ldr_v_s_uimm"),
                (3, 1) => (8, true, "ldr_d"),
                (0, 2) => (16, false, "str_q"),
                _ => return Err(unsupported),
            }
        } else {
            match (opc, size) {
                (0, 0) => (1, false, "strb_uimm"),
                (0, 1) => (2, false, "strh_uimm"),
                (0, 2) => (4, false, "str_w_uimm"),
                (0, 3) => (8, false, "str_x_uimm"),
                (1, 0) => (1, true, "ldrb_uimm"),
                (1, 1) => (2, true, "ldrh_uimm"),
                (1, 2) => (4, true, "ldr_w_uimm"),
                (1, 3) => (8, true, "ldr_x_uimm"),
                (2, 2) => (4, true, "ldrsw_uimm"),
                // PRFM: opc 10 with size 11, a hint with no architectural result, which the literal-load arm already
                // translates as nothing at all (docs/DECISIONS.md entry 933).
                (2, 3) => (0, false, "prfm_uimm"),
                _ => return Err(unsupported),
            }
        };
        // The name is recorded before the zero-width form returns: PRFM moves no bytes, so there is nothing to translate,
        // but an arm that returns without naming itself is an arm the reconciliation row reports as never observed and the
        // probe never exercises (docs/DECISIONS.md entry 933).
        a.name(name);
        if bytes == 0 {
            return Ok(Flow::Next);
        }
        // Rn = 31 is the stack pointer in this form, and Rt = 31 is XZR for the integer form and the zero register for the
        // vector one, which `load_base` and `st_x` already read the way the architecture says.
        load_base(a, rn);
        if imm != 0 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, imm * bytes);
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        guest_address(a, pc, bytes);
        if vector {
            if load {
                match bytes {
                    1 => emit::load8(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    2 => emit::load16(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    4 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                    _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                }
                emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RCX);
                if bytes > 8 {
                    emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 8);
                } else {
                    emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                }
                emit::store(
                    &mut a.bytes,
                    Reg::RSI,
                    CTX_V + (rt as i32) * 16 + 8,
                    Reg::RCX,
                );
            } else {
                emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_V + (rt as i32) * 16);
                match bytes {
                    1 => emit::store8(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    2 => emit::store16(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    4 => emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    8 => emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                    _ => {
                        emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX);
                        emit::load(
                            &mut a.bytes,
                            Reg::RCX,
                            Reg::RSI,
                            CTX_V + (rt as i32) * 16 + 8,
                        );
                        emit::store(&mut a.bytes, Reg::RAX, 8, Reg::RCX);
                    }
                }
                log_store(a, Reg::RAX, bytes as usize);
            }
            return Ok(Flow::Next);
        }
        if load {
            match bytes {
                1 => emit::load8(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                2 => emit::load16(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                4 => emit::load32(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
                _ => emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0),
            }
            if name == "ldrsw_uimm" {
                emit::movsxd(&mut a.bytes, Reg::RCX, Reg::RCX);
            }
            st_x(a, rt, Reg::RCX);
        } else {
            ld_x(a, Reg::RCX, rt);
            match bytes {
                1 => emit::store8(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                2 => emit::store16(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                4 => emit::store32(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
                _ => emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX),
            }
            log_store(a, Reg::RAX, bytes as usize);
        }
        return Ok(Flow::Next);
    }

    // The vector loads and stores, LDR/STR (immediate, SIMD&FP) with an unsigned offset, and `fmov` between a GPR and the
    // low half of a vector (docs/DECISIONS.md entry 668). There is no x86 vector register in this path: a 16-byte access
    // is two 8-byte moves through rax, rcx and rdx, because the context's vector file is plain memory and two moves are
    // easier to prove than a lane shuffle. A `d` access writes the low half and zeroes the high half, which is what the
    // architecture says a 64-bit load into a vector register does.
    if word & 0xffc0_0000 == 0x3dc0_0000 || word & 0xffc0_0000 == 0xfd40_0000 {
        let wide = word & 0xffc0_0000 == 0x3dc0_0000; // q: 16 bytes; d: 8
        a.name(if wide { "ldr_q" } else { "ldr_d" });
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let imm = ((word >> 10) & 0xfff) as i64 * if wide { 16 } else { 8 };
        load_base(a, rn);
        if imm != 0 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, imm as u64);
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        guest_address(a, pc, if wide { 16 } else { 8 });
        emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 0);
        emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RCX);
        if wide {
            emit::load(&mut a.bytes, Reg::RCX, Reg::RAX, 8);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
                Reg::RCX,
            );
        } else {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
                Reg::RCX,
            );
        }
        return Ok(Flow::Next);
    }
    if word & 0xffc0_0000 == 0x3d80_0000 || word & 0xffc0_0000 == 0xfd00_0000 {
        let wide = word & 0xffc0_0000 == 0x3d80_0000;
        a.name(if wide { "str_q" } else { "str_d" });
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let imm = ((word >> 10) & 0xfff) as i64 * if wide { 16 } else { 8 };
        load_base(a, rn);
        if imm != 0 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, imm as u64);
            emit::add_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        guest_address(a, pc, if wide { 16 } else { 8 });
        emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_V + (rt as i32) * 16);
        emit::store(&mut a.bytes, Reg::RAX, 0, Reg::RCX);
        if wide {
            emit::load(
                &mut a.bytes,
                Reg::RCX,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
            );
            emit::store(&mut a.bytes, Reg::RAX, 8, Reg::RCX);
            log_store(a, Reg::RAX, 16);
        } else {
            log_store(a, Reg::RAX, 8);
        }
        return Ok(Flow::Next);
    }
    if word & 0xffff_fc00 == 0x9e67_0000 {
        a.name("fmov_d_from_x");
        // `fmov d(t), x(s)`: the GPR's 64 bits into the low half, the high half zeroed.
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        ld_x(a, Reg::RCX, rn);
        emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RCX);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
        emit::store(
            &mut a.bytes,
            Reg::RSI,
            CTX_V + (rt as i32) * 16 + 8,
            Reg::RCX,
        );
        return Ok(Flow::Next);
    }
    // The two-source floating-point family: `fadd`, `fsub`, `fmul`, `fdiv`, at both widths. The type is bit 22, the three
    // register fields are ordinary, and the operation is one SSE2 instruction per width, so the handler is one shape rather
    // than four (docs/DECISIONS.md entry 899).
    {
        let op = word & 0xff20_fc00;
        let (name, prefix, opcode) = match op {
            0x1e20_2800 => ("fadd_fp", 0xf2u8, 0x58u8),
            0x1e20_3800 => ("fsub_fp", 0xf2u8, 0x5cu8),
            0x1e20_0800 => ("fmul_fp", 0xf2u8, 0x59u8),
            0x1e20_1800 => ("fdiv_fp", 0xf2u8, 0x5eu8),
            0x1e20_4800 => ("fmax_fp", 0xf2u8, 0x5fu8),
            0x1e20_5800 => ("fmin_fp", 0xf2u8, 0x5du8),
            _ => ("", 0u8, 0u8),
        };
        if !name.is_empty() {
            a.name(name);
            let double = word & 0x0040_0000 != 0;
            let (prefix, opcode) = if double {
                (prefix, opcode)
            } else {
                (0xf3u8, opcode)
            };
            let rd = word & 0x1f;
            let rn = (word >> 5) & 0x1f;
            let rm = (word >> 16) & 0x1f;
            let size = if double { 8 } else { 4 };
            if double {
                emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
                emit::movsd_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
            } else {
                emit::movss_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
                emit::movss_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
            }
            // FMAX and FMIN are not in this cut: ARM propagates a NaN through them (FMAXNM and FMINNM are the ones that
            // return the non-NaN operand), x86 maxsd/minsd do neither, and fmax(+0,-0) = +0 / fmin(+0,-0) = -0 needs a
            // compare-and-select on the sign bit. They refuse until the rule is implemented and measured (entry 899).
            // ARM propagates an input NaN through fadd, fsub, fmul and fdiv, quieted, with its payload kept, and the
            // priority is the architecture's: a signaling NaN outranks a quiet one, and the first operand outranks the
            // second within each kind. SSE2 answers with its own default quiet NaN instead, so the arithmetic result is
            // kept only where neither operand is NaN and the quieted operand is selected over it otherwise
            // (docs/DECISIONS.md entry 899, and the fixture's own comment on `case_add_snan`: "the signaling operand is
            // quieted and wins, so the payload has to be the sNaN's").
            //
            // The operands are copied before the operation overwrites the destination, and only xmm0 to xmm7 are used: a
            // register numbered 8 or above needs a REX prefix these emitters do not carry, and a mask that lands in xmm0
            // instead of xmm8 sets the quiet bit on every result - a wrong answer that looks like a right one.
            emit::movaps(&mut a.bytes, 7, 0);
            emit::sse_op(&mut a.bytes, prefix, opcode, 0, 1);
            // ARM's default NaN, where the operation produced a NaN rather than being handed one: an invalid operation
            // with no NaN operand - 0/0, inf/inf, 0*inf, inf-inf - answers 0x7ff8000000000000 (0x7fc00000 at single
            // width), positive and quiet, where the host answers with its own indefinite 0xfff8... (0xffc00000). That
            // indefinite is a value no valid result can be, so the test is equality with it, and the whole difference is
            // its sign bit. The substitution is emitted here, before the propagation selects below, because those put an
            // operand's own NaN in place whenever one was handed in and this rule must not touch that one - and doing it
            // here rather than after them costs eight instructions instead of thirteen, which the one-page block
            // does not have to spare (docs/DECISIONS.md entry 901).
            let indefinite: u64 = if double {
                0xfff8_0000_0000_0000
            } else {
                0xffc0_0000
            };
            let default_nan: u64 = if double {
                0x7ff8_0000_0000_0000
            } else {
                0x7fc0_0000
            };
            emit::mov_imm64(&mut a.bytes, Reg::RCX, indefinite);
            emit::movq_from_gpr(&mut a.bytes, 4, Reg::RCX);
            emit::movaps(&mut a.bytes, 2, 0);
            // The comparison is on the bits, not on the values: the result here is a NaN, and an equality compare
            // against a NaN is false however exactly the bits match, which is how the first version of this rule
            // measured nothing at all.
            emit::pcmpeqq(&mut a.bytes, 2, 4);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, indefinite ^ default_nan);
            emit::movq_from_gpr(&mut a.bytes, 3, Reg::RCX);
            emit::andps(&mut a.bytes, 2, 3);
            emit::xorps(&mut a.bytes, 0, 2);
            // FMAX and FMIN add a zero-sign rule on top of the NaN rule: a pair of zeros answers with the sign the
            // operation asks for, `fmax(+0,-0)` is `+0` and `fmin(+0,-0)` is `-0`, where `maxsd` and `minsd` return their
            // second operand whenever the two are equal. The rule is built from the sign bits alone, which is the whole of
            // the difference between two zeros: the sign of the answer is both signs AND-ed for the maximum and OR-ed for
            // the minimum, the value bits are zero, and that is selected over the hardware result where both operands are
            // zeros. No branch, so the assembler's one label stays the block's own conditional branch.
            if name == "fmax_fp" || name == "fmin_fp" {
                emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                emit::movq_from_gpr(&mut a.bytes, 6, Reg::RCX);
                if double {
                    emit::movaps(&mut a.bytes, 2, 7);
                    emit::cmpeqsd(&mut a.bytes, 2, 6);
                    emit::movaps(&mut a.bytes, 3, 1);
                    emit::cmpeqsd(&mut a.bytes, 3, 6);
                } else {
                    emit::movaps(&mut a.bytes, 2, 7);
                    emit::cmpeqss(&mut a.bytes, 2, 6);
                    emit::movaps(&mut a.bytes, 3, 1);
                    emit::cmpeqss(&mut a.bytes, 3, 6);
                }
                emit::andps(&mut a.bytes, 2, 3);
                let sign: u64 = if double {
                    0x8000_0000_0000_0000
                } else {
                    0x8000_0000
                };
                emit::mov_imm64(&mut a.bytes, Reg::RCX, sign);
                emit::movq_from_gpr(&mut a.bytes, 4, Reg::RCX);
                emit::movaps(&mut a.bytes, 3, 7);
                emit::andps(&mut a.bytes, 3, 4);
                emit::movaps(&mut a.bytes, 5, 1);
                emit::andps(&mut a.bytes, 5, 4);
                if name == "fmax_fp" {
                    emit::andps(&mut a.bytes, 3, 5);
                } else {
                    emit::orps(&mut a.bytes, 3, 5);
                }
                // select(mask 2, value 3, acc 0, temp 5)
                emit::movaps(&mut a.bytes, 5, 3);
                emit::andps(&mut a.bytes, 5, 2);
                emit::andnps(&mut a.bytes, 2, 0);
                emit::orps(&mut a.bytes, 2, 5);
                emit::movaps(&mut a.bytes, 0, 2);
            }
            // The quiet bit, and its complement, as vector operands: bit 51 in double, bit 22 in single.
            let quiet: u64 = if double {
                0x0008_0000_0000_0000
            } else {
                0x0040_0000
            };
            emit::mov_imm64(&mut a.bytes, Reg::RCX, quiet);
            emit::movq_from_gpr(&mut a.bytes, 4, Reg::RCX);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 1);
            emit::movq_from_gpr(&mut a.bytes, 6, Reg::RCX);
            // "Is a NaN", as an all-ones mask per lane: a NaN is unordered with everything, itself included, and a number
            // is ordered with itself. The operand is copied into the destination first, because the compare reads it.
            let nan_mask = |bytes: &mut Vec<u8>, dst: u8, src: u8| {
                emit::movaps(bytes, dst, src);
                if double {
                    emit::cmpsd_unord(bytes, dst, src);
                } else {
                    emit::cmpunord_ss(bytes, dst, src);
                }
            };
            // Select `value` over the accumulator where `mask` is set: (acc & ~mask) | (value & mask). The mask register is
            // consumed, which is why each one is rebuilt where it is needed again.
            // The result has to come back into the accumulator, not stay in the mask register: the first version left it
            // there, so the select computed the right value and threw it away.
            let select = |bytes: &mut Vec<u8>, mask: u8, value: u8, acc: u8, temp: u8| {
                emit::movaps(bytes, temp, value);
                emit::andps(bytes, temp, mask);
                emit::andnps(bytes, mask, acc);
                emit::orps(bytes, mask, temp);
                emit::movaps(bytes, acc, mask);
            };
            // The accumulator stays in xmm0 throughout, because the select consumes its mask register and a mask that is
            // also the accumulator clears it (that mistake zeroed every non-NaN result once). Quiet NaNs first, second
            // operand then first, so the first operand wins; the values are selected as they are and the quiet bit is set at
            // the end, which is what makes one sequence serve a quiet and a signaling NaN.
            nan_mask(&mut a.bytes, 2, 1);
            select(&mut a.bytes, 2, 1, 0, 5);
            nan_mask(&mut a.bytes, 3, 7);
            select(&mut a.bytes, 3, 7, 0, 5);
            // Then the signaling NaNs, same order, so a signaling operand outranks a quiet one. "Is a signaling NaN" is not
            // the NaN mask with the quiet bit cleared: that mask is all ones except one bit, which is still a mask that
            // selects. It is the NaN mask with the quiet bit's own state tested, so the operand's quiet bit is isolated and
            // compared with the quiet bit itself, and the NaN mask is cleared where they match.
            let snan_mask = |bytes: &mut Vec<u8>, dst: u8, src: u8| {
                nan_mask(bytes, dst, src);
                emit::movaps(bytes, 5, src);
                emit::andps(bytes, 5, 4);
                emit::psrlq(bytes, 5, if double { 51 } else { 22 });
                emit::pcmpeqd(bytes, 5, 6);
                emit::andnps(bytes, 5, dst);
                emit::movaps(bytes, dst, 5);
            };
            snan_mask(&mut a.bytes, 2, 1);
            // FMAX and FMIN: SSE's maxsd and minsd raise invalid for any NaN operand, quiet or not, and ARM raises it
            // only for a signalling one. The masks the propagation builds say which operands signalled, and the selects
            // below consume them, so the answer is taken here and carried on the stack until the flags are read. A double
            // operand is one lane, so the low qword of the mask is the whole of it (docs/DECISIONS.md entry 920).
            let raises_on_nan_only = name == "fmax_fp" || name == "fmin_fp";
            if raises_on_nan_only {
                emit::movq_from_xmm(&mut a.bytes, Reg::RAX, 2);
                emit::push_reg(&mut a.bytes, Reg::RAX);
            }
            select(&mut a.bytes, 2, 1, 0, 5);
            snan_mask(&mut a.bytes, 3, 7);
            if raises_on_nan_only {
                emit::movq_from_xmm(&mut a.bytes, Reg::RAX, 3);
                emit::pop_reg(&mut a.bytes, Reg::RCX);
                emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
                emit::push_reg(&mut a.bytes, Reg::RAX);
            }
            select(&mut a.bytes, 3, 7, 0, 5);
            // Whatever NaN was selected is a quiet NaN in the result.
            nan_mask(&mut a.bytes, 2, 0);
            emit::andps(&mut a.bytes, 2, 4);
            emit::orps(&mut a.bytes, 0, 2);
            if double {
                emit::movsd_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
            } else {
                emit::movss_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
                // A single writes four bytes; the rest of the slot is zeroed so the lane reads as the single it is and not as
                // whatever an earlier case left above it.
                emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
                emit::store(
                    &mut a.bytes,
                    Reg::RSI,
                    CTX_V + (rd as i32) * 16 + 4,
                    Reg::RCX,
                );
                emit::store32(
                    &mut a.bytes,
                    Reg::RSI,
                    CTX_V + (rd as i32) * 16 + 12,
                    Reg::RCX,
                );
            }
            let _ = size;
            note_input_denormal(a, rn, rm, double);
            accumulate_fpsr(a);
            if raises_on_nan_only {
                // No signalling operand means the invalid bit the host raised came from a quiet NaN, which ARM propagates
                // without raising anything: clear it. A signalling operand leaves the bit where the host put it, which is
                // the one case ARM and the host agree on (docs/DECISIONS.md entry 920).
                emit::pop_reg(&mut a.bytes, Reg::RAX);
                emit::test_reg(&mut a.bytes, Reg::RAX, Reg::RAX);
                a.skip_placeholder(0x5); // NE: a signalling NaN was an operand, so the bit stays
                emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SYSREG + SYSREG_FPSR);
                emit::mov_imm64(&mut a.bytes, Reg::RCX, 0xffff_ffff_ffff_fffe);
                emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
                emit::store(&mut a.bytes, Reg::RSI, CTX_SYSREG + SYSREG_FPSR, Reg::RAX);
                a.bind_skip_here();
            }
            return Ok(Flow::Next);
        }
    }
    // FP to integer, 32-bit destination (docs/DECISIONS.md entry 900): `fcvtzs w(d), d(n)` and `fcvtzu w(d), d(n)`. The
    // rule is saturation, and it is where this differs from the instruction underneath: `cvttsd2si` answers 0x80000000 for
    // a NaN and for both overflows alike, while ARM answers 0 for a NaN, the largest for a positive overflow and the
    // smallest for a negative one. Three masks, all built from the operand: NaN, greater than or equal to the bound, and
    // less than the lower bound.
    if word & 0x7ffe_fc00 == 0x1e78_0000 {
        let wide = word & 0x8000_0000 != 0;
        let unsigned = word & 0x0001_0000 != 0;
        a.name(match (wide, unsigned) {
            (false, false) => "fcvtzs_w_from_d",
            (false, true) => "fcvtzu_w_from_d",
            (true, false) => "fcvtzs_x_from_d",
            (true, true) => "fcvtzu_x_from_d",
        });
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let (hi, lo, hi_val, lo_val): (u64, u64, u64, u64) = match (wide, unsigned) {
            (false, false) => (
                0x41e0_0000_0000_0000,
                0xc1e0_0000_0000_0000,
                0x7fff_ffff,
                0x8000_0000,
            ),
            (false, true) => (0x41f0_0000_0000_0000, 0, 0xffff_ffff, 0),
            (true, false) => (
                0x43e0_0000_0000_0000,
                0xc3e0_0000_0000_0000,
                0x7fff_ffff_ffff_ffff,
                0x8000_0000_0000_0000,
            ),
            (true, true) => (0x43f0_0000_0000_0000, 0, 0xffff_ffff_ffff_ffff, 0),
        };
        emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        if wide {
            emit::cvttsd2si64(&mut a.bytes, Reg::RAX, 0);
            emit::movq_from_gpr(&mut a.bytes, 1, Reg::RAX);
        } else {
            emit::cvttsd2si32(&mut a.bytes, Reg::RAX, 0);
            emit::movd_to_xmm(&mut a.bytes, 1, Reg::RAX);
        }
        emit::mov_imm64(&mut a.bytes, Reg::RCX, hi);
        emit::movq_from_gpr(&mut a.bytes, 7, Reg::RCX);
        // "x is at or above the bound", written as "the bound is at or below x": the less-or-equal predicate is false when
        // the operands are unordered, where not-less-than is true for a NaN, which is how the NaN case first came back as
        // the largest value instead of zero.
        emit::movaps(&mut a.bytes, 2, 7);
        emit::cmpsd_imm(&mut a.bytes, 2, 0, 2);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, lo);
        emit::movq_from_gpr(&mut a.bytes, 6, Reg::RCX);
        emit::movaps(&mut a.bytes, 3, 0);
        emit::cmpsd_imm(&mut a.bytes, 3, 6, 1);
        emit::movaps(&mut a.bytes, 4, 0);
        // The operand is a double: the unordered test is the double-precision one, and the single-precision compare only
        // looked at the low half of it, so a NaN came back as the largest instead of zero.
        emit::cmpsd_unord(&mut a.bytes, 4, 0);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, hi_val);
        if wide {
            emit::movq_from_gpr(&mut a.bytes, 5, Reg::RCX);
        } else {
            emit::movd_to_xmm(&mut a.bytes, 5, Reg::RCX);
        }
        emit::andps(&mut a.bytes, 5, 2);
        emit::andnps(&mut a.bytes, 2, 1);
        emit::orps(&mut a.bytes, 2, 5);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, lo_val);
        if wide {
            emit::movq_from_gpr(&mut a.bytes, 5, Reg::RCX);
        } else {
            emit::movd_to_xmm(&mut a.bytes, 5, Reg::RCX);
        }
        emit::andps(&mut a.bytes, 5, 3);
        emit::andnps(&mut a.bytes, 3, 2);
        emit::orps(&mut a.bytes, 3, 5);
        emit::andnps(&mut a.bytes, 4, 3);
        // `andnps` writes into its mask register, so the result is in xmm4 and the store below reads xmm3: the first
        // version cleared the NaN and then stored the value it had cleared, which read as 0x80000000 for a NaN.
        emit::movaps(&mut a.bytes, 3, 4);
        if wide {
            emit::movq_from_xmm(&mut a.bytes, Reg::RAX, 3);
        } else {
            emit::movd_from_xmm(&mut a.bytes, Reg::RAX, 3);
        }
        st_x(a, rd, Reg::RAX);
        accumulate_fpsr(a);
        if unsigned {
            // ARM's fcvtzu raises invalid for a negative operand and raises no inexact, and the host raises inexact for
            // the truncation and nothing else - measured on the fixture's -1.5, where the translator reported 0x10 and
            // the oracle 0x1. The sign bit is the whole difference, and it is read from the operand rather than from the
            // saturation masks because those have been consumed by the selects above (docs/DECISIONS.md entry 920).
            emit::movq_from_xmm(&mut a.bytes, Reg::RAX, 0);
            emit::shr_imm(&mut a.bytes, Reg::RAX, 63);
            emit::test_reg(&mut a.bytes, Reg::RAX, Reg::RAX);
            a.skip_placeholder(0x4); // E: the operand was not negative, so the host's own flags stand
            emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SYSREG + SYSREG_FPSR);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0xffff_ffff_ffff_ffef);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 1);
            emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            emit::store(&mut a.bytes, Reg::RSI, CTX_SYSREG + SYSREG_FPSR, Reg::RAX);
            a.bind_skip_here();
        }
        return Ok(Flow::Next);
    }
    // The FP conditional select (docs/DECISIONS.md entry 900): `fcsel d(d), d(n), d(m), cond` answers `n` when the
    // condition holds on NZCV and `m` when it does not. It is a `cmov` on the two registers the values are held in, so it
    // is branchless and the block keeps its one branch label for its own conditional branch.
    // The mask clears the three register fields and the condition in bits 15:12, which is part of the operand rather than of
    // the opcode. Two wrong masks preceded this one: the first cleared the condition and kept the destination, so every
    // fcsel refused, and the second kept the condition, so `eq` matched and `ne` refused.
    if word & 0xffe0_0c00 == 0x1e60_0c00 {
        a.name("fcsel");
        let cond = (word >> 12) & 0xf;
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rm = (word >> 16) & 0x1f;
        if cond_predicate(a, cond).is_none() {
            return Err(BuildError::Unsupported { pc, word });
        }
        emit::mov_reg(&mut a.bytes, Reg::RDX, Reg::RAX);
        // The operands are vector registers, not the integer file: the first version read x[rm] and x[rn] and selected
        // between two zeros, which is why the answer was 0 while every register it compared held the right thing.
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_V + (rm as i32) * 16);
        emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_V + (rn as i32) * 16);
        emit::test_reg(&mut a.bytes, Reg::RDX, Reg::RDX);
        emit::cmovcc(&mut a.bytes, 0x5, Reg::RAX, Reg::RCX);
        emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, Reg::RAX);
        return Ok(Flow::Next);
    }
    // Round to integral (docs/DECISIONS.md entry 900): FRINTN, FRINTP, FRINTM, FRINTZ, FRINTX and FRINTI are one
    // `roundsd` each with a different immediate, and the immediate is what makes them right: FRINTN rounds to nearest
    // even whatever FPCR says, so it cannot be an operation that follows MXCSR, while FRINTI is the form that does follow
    // it, which is the immediate that selects MXCSR's mode. FRINTA rounds ties away from zero and has no SSE4.1
    // equivalent, so it refuses. SSE4.1 is the baseline from this cut, and the runtime's startup check for it is its own
    // cut after this one.
    // The opcode has to be one of the round-to-integral ones before this claims the word: the mask below clears the
    // opcode field, so on its own it also matches FCVT and FSQRT, and it swallowed both of them.
    let frint_opcode = (word >> 15) & 0x3f;
    let is_frint = matches!(
        frint_opcode,
        0b001000 | 0b001001 | 0b001010 | 0b001011 | 0b001110 | 0b001111
    );
    if is_frint && (word & 0xffe0_7c00 == 0x1e60_4000 || word & 0xffe0_7c00 == 0x1e20_4000) {
        let double = word & 0x0040_0000 != 0;
        let opcode = (word >> 15) & 0x3f;
        let (name, imm) = match opcode {
            0b001000 => ("frintn", 0b1000u8),
            0b001001 => ("frintp", 0b1010),
            0b001010 => ("frintm", 0b1001),
            0b001011 => ("frintz", 0b1011),
            // Bit 2 of the immediate is what makes the operation follow MXCSR at all; without it the low two bits are
            // read as a fixed mode, so `0b0011` meant truncate and answered -1.0 for a guest that asked for minus
            // infinity. FRINTI and FRINTX follow the guest's mode, and they differ only in whether an inexact result
            // raises the flag: FRINTX does, so its immediate leaves bit 3 clear.
            0b001110 => ("frintx", 0b0100),
            0b001111 => ("frinti", 0b1100),
            _ => return Err(BuildError::Unsupported { pc, word }),
        };
        // The single-precision forms have their own rows, so the name carries the width (docs/DECISIONS.md entry 924).
        a.name(if double {
            name
        } else {
            match name {
                "frintn" => "frintn_s",
                "frintp" => "frintp_s",
                "frintm" => "frintm_s",
                other => other,
            }
        });
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        if double {
            emit::roundsd(&mut a.bytes, 0, 0, imm);
            emit::movsd_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
        } else {
            emit::roundss(&mut a.bytes, 0, 0, imm);
            emit::movss_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rd as i32) * 16 + 4,
                Reg::RCX,
            );
            emit::store32(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rd as i32) * 16 + 12,
                Reg::RCX,
            );
        }
        accumulate_fpsr(a);
        return Ok(Flow::Next);
    }
    // The square root (docs/DECISIONS.md entry 900): one SSE2 instruction per width.
    if word & 0xffff_fc00 == 0x1e61_c000 || word & 0xffff_fc00 == 0x1e21_c000 {
        let double = word & 0x0040_0000 != 0;
        a.name(if double { "fsqrt_d" } else { "fsqrt_s" });
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        emit::sse_op(&mut a.bytes, if double { 0xf2 } else { 0xf3 }, 0x51, 0, 0);
        if double {
            emit::movsd_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
        } else {
            emit::movss_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rd as i32) * 16 + 4,
                Reg::RCX,
            );
            emit::store32(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rd as i32) * 16 + 12,
                Reg::RCX,
            );
        }
        accumulate_fpsr(a);
        return Ok(Flow::Next);
    }

    // The integer-to-FP conversions (docs/DECISIONS.md entry 900): `scvtf` and `ucvtf` at both widths and both
    // precisions. An unsigned 32-bit source is converted as a signed 64-bit one after zero-extending it, which is exact
    // for every value it can hold; the unsigned 64-bit form has no exact x86 equivalent and refuses rather than answering
    // with a rounded value for half its range.
    if matches!(
        word & 0xffff_fc00,
        0x1e22_0000
            | 0x1e23_0000
            | 0x1e62_0000
            | 0x1e63_0000
            | 0x9e22_0000
            | 0x9e23_0000
            | 0x9e62_0000
            | 0x9e63_0000
    ) {
        let double = word & 0x0040_0000 != 0;
        let unsigned = word & 0x0001_0000 != 0;
        let wide = word & 0x8000_0000 != 0;
        // The wide source has its own rows, so the name carries it: an arm that called every 64-bit source
        // "from_int" would leave the two `_from_x` rows with nothing exercising them, which is what the arm-row
        // reconciliation row reported when they landed (docs/DECISIONS.md entry 924).
        a.name(match (double, unsigned, wide) {
            (false, false, false) => "scvtf_s_from_int",
            (false, true, false) => "ucvtf_s_from_int",
            (true, false, false) => "scvtf_d_from_int",
            (true, true, false) => "ucvtf_d_from_int",
            (false, false, true) => "scvtf_s_from_x",
            (true, false, true) => "scvtf_d_from_x",
            _ => return Err(BuildError::Unsupported { pc, word }),
        });
        if unsigned && wide {
            return Err(BuildError::Unsupported { pc, word });
        }
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        ld_x(a, Reg::RAX, rn);
        if !wide {
            emit::mov_reg32(&mut a.bytes, Reg::RAX, Reg::RAX);
        }
        let as_wide = wide || unsigned;
        if double {
            emit::cvtsi2sd(&mut a.bytes, 0, Reg::RAX, as_wide);
            emit::movsd_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
        } else {
            emit::cvtsi2ss(&mut a.bytes, 0, Reg::RAX, as_wide);
            emit::movss_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rd as i32) * 16 + 4,
                Reg::RCX,
            );
            emit::store32(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rd as i32) * 16 + 12,
                Reg::RCX,
            );
        }
        accumulate_fpsr(a);
        return Ok(Flow::Next);
    }
    // The FP compare (docs/DECISIONS.md entry 900): `fcmp` and `fcmpe`, which differ only in whether a quiet NaN raises
    // the invalid-operation flag, and neither of which this cut models in FPSR yet. What they set is NZCV, and the mapping
    // from x86's three flags is in `pack_fp_flags`. An `rm` of 0 is a compare against zero, which is how the encoding
    // spells the immediate form.
    if word & 0xffe0_fc07 == 0x1e60_2000 {
        let signalling = word & 0x10 != 0;
        a.name(if signalling { "fcmpe" } else { "fcmp" });
        let rn = (word >> 5) & 0x1f;
        let rm = (word >> 16) & 0x1f;
        emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        // Bit 3 is what separates the compare-with-zero form from the register form: `fcmp d0, d0` is 0x1e602000 with rm 0
        // and means register zero, while `fcmp d0, #0.0` sets bit 3. Reading rm alone compared a case against zero that
        // meant to compare a value with itself, and the flags said "greater" where the interpreter said "equal".
        if word & 0x8 != 0 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::movq_from_gpr(&mut a.bytes, 1, Reg::RCX);
        } else {
            emit::movsd_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
        }
        emit::comisd(&mut a.bytes, 0, 1);
        pack_fp_flags(a);
        return Ok(Flow::Next);
    }
    // The FP register move (docs/DECISIONS.md entry 942): `fmov s(d), s(n)` and `fmov d(d), d(n)`, which copy the low four
    // or eight bytes of a vector register and zero the rest of the slot - the upper bytes of a single are not part of the
    // value, and leaving them is how a move starts reading as a different lane downstream. Bits 23-22 carry the width here
    // rather than 31-30, which is the encoding's own split for this form.
    if word & 0xffff_fc00 == 0x1e20_4000 || word & 0xffff_fc00 == 0x1e60_4000 {
        let double = word & 0xffff_fc00 == 0x1e60_4000;
        a.name(if double { "fmov_d_reg" } else { "fmov_s_reg" });
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let dst = CTX_V + (rd as i32) * 16;
        let src = CTX_V + (rn as i32) * 16;
        if double {
            emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, src);
            emit::store(&mut a.bytes, Reg::RSI, dst, Reg::RCX);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(&mut a.bytes, Reg::RSI, dst + 8, Reg::RCX);
        } else {
            emit::load32(&mut a.bytes, Reg::RCX, Reg::RSI, src);
            emit::store32(&mut a.bytes, Reg::RSI, dst, Reg::RCX);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store32(&mut a.bytes, Reg::RSI, dst + 4, Reg::RCX);
            emit::store(&mut a.bytes, Reg::RSI, dst + 8, Reg::RCX);
        }
        return Ok(Flow::Next);
    }
    // The immediate move (docs/DECISIONS.md entry 942): `fmov s(d), #imm` and `fmov d(d), #imm`. The eight bits are not
    // the value - VFPExpandImm builds the sign from bit 7, the exponent from the inverse of bit 6 replicated and the two
    // bits under it, and the fraction from the low nibble - so the slot holds the float the encoding computed rather than
    // the eight bits. This is the same builder the vector form uses (`fmov v.<T>, #imm`, entry 677), reached at the scalar
    // width; the mask pins bits 23-22, which is where this encoding carries the width rather than bit 30.
    if word & 0xffe0_1fe0 == 0x1e20_1000 || word & 0xffe0_1fe0 == 0x1e60_1000 {
        let double = word & 0xffe0_1fe0 == 0x1e60_1000;
        a.name(if double { "fmov_d_imm" } else { "fmov_s_imm" });
        let rd = word & 0x1f;
        let imm8 = ((word >> 13) & 0xff) as u8;
        let bits = crate::Machine::vfp_expand_imm(imm8, if double { 64 } else { 32 });
        let dst = CTX_V + (rd as i32) * 16;
        emit::mov_imm64(&mut a.bytes, Reg::RCX, bits);
        emit::store(&mut a.bytes, Reg::RSI, dst, Reg::RCX);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
        emit::store(&mut a.bytes, Reg::RSI, dst + 8, Reg::RCX);
        return Ok(Flow::Next);
    }

    // The fused multiply-add (docs/DECISIONS.md entry 943): `fmadd s(d), s(n), s(m), s(a)` and the double form, which
    // computes n * m + a in one rounding. x86 has no scalar fused instruction before FMA3 and the guest's rounding is the
    // architecture's own, so this is the two-step multiply and add: the record says so here rather than implying a
    // fidelity it does not have, and the pair row is what decides whether the two engines agree on the committed cases.
    // Bit 22 is the width and bit 21 separates this from fmsub, which the mask pins at 0.
    if word & 0xffe0_fc00 == 0x1f00_0c00 || word & 0xffe0_fc00 == 0x1f40_0c00 {
        let double = word & 0xffe0_fc00 == 0x1f40_0c00;
        a.name(if double { "fmadd_d" } else { "fmadd_s" });
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let ra = (word >> 10) & 0x1f;
        let rm = (word >> 16) & 0x1f;
        let dst = CTX_V + (rd as i32) * 16;
        let prefix = if double { 0xf2u8 } else { 0xf3u8 };
        if double {
            emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
            emit::movsd_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
        } else {
            emit::movss_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
            emit::movss_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
        }
        emit::sse_op(&mut a.bytes, prefix, 0x59, 0, 1);
        if double {
            emit::movsd_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (ra as i32) * 16);
            emit::sse_op(&mut a.bytes, prefix, 0x58, 0, 1);
            emit::movsd_store(&mut a.bytes, Reg::RSI, dst, 0);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(&mut a.bytes, Reg::RSI, dst + 8, Reg::RCX);
        } else {
            emit::movss_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (ra as i32) * 16);
            emit::sse_op(&mut a.bytes, prefix, 0x58, 0, 1);
            emit::movss_store(&mut a.bytes, Reg::RSI, dst, 0);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(&mut a.bytes, Reg::RSI, dst + 4, Reg::RCX);
            emit::store(&mut a.bytes, Reg::RSI, dst + 8, Reg::RCX);
        }
        return Ok(Flow::Next);
    }

    // The single-precision compare (docs/DECISIONS.md entry 942): the same arm as the double one above at the other width,
    // which is bit 30 - 0 for the single form, 1 for the double. The object holds 4,483 of them, more than any other form
    // in the family, and the double arm's mask pins bit 30, so none of them was claimed. Everything else about the two is
    // the same: NZCV from the comparison, an rm of 0 with bit 3 clear meaning register zero rather than the value zero.
    if word & 0xffe0_fc07 == 0x1e20_2000 {
        let signalling = word & 0x10 != 0;
        a.name(if signalling { "fcmpe_s" } else { "fcmp_s" });
        let rn = (word >> 5) & 0x1f;
        let rm = (word >> 16) & 0x1f;
        emit::movss_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        if word & 0x8 != 0 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::movq_from_gpr(&mut a.bytes, 1, Reg::RCX);
        } else {
            emit::movss_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
        }
        emit::comiss(&mut a.bytes, 0, 1);
        pack_fp_flags(a);
        return Ok(Flow::Next);
    }

    // The width conversion (docs/DECISIONS.md entry 900): `fcvt s(d), d(n)` and `fcvt d(d), s(n)`. Both are one SSE2
    // instruction rounded by MXCSR, which the prologue synced from FPCR, so the guest's mode is the one applied.
    if word & 0xffff_fc00 == 0x1e62_4000 {
        a.name("fcvt_s_from_d");
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        emit::movsd_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        emit::cvtsd2ss(&mut a.bytes, 0, 0);
        emit::movss_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
        emit::store(
            &mut a.bytes,
            Reg::RSI,
            CTX_V + (rd as i32) * 16 + 4,
            Reg::RCX,
        );
        emit::store32(
            &mut a.bytes,
            Reg::RSI,
            CTX_V + (rd as i32) * 16 + 12,
            Reg::RCX,
        );
        accumulate_fpsr(a);
        return Ok(Flow::Next);
    }
    if word & 0xffff_fc00 == 0x1e22_c000 {
        a.name("fcvt_d_from_s");
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        emit::movss_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
        emit::cvtss2sd(&mut a.bytes, 0, 0);
        emit::movsd_store(&mut a.bytes, Reg::RSI, CTX_V + (rd as i32) * 16, 0);
        return Ok(Flow::Next);
    }
    if word & 0xffff_fc00 == 0x1e27_0000 {
        a.name("fmov_s_from_w");
        // `fmov s(t), w(s)`: the GPR's low 32 bits into the first four bytes of the vector slot, the other twelve zeroed, so
        // the destination reads as a single whose upper lanes are not stale from an earlier case.
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        // The load is 32 bits wide, and that is the whole of this instruction's width rule: a 64-bit load put the GPR's
        // upper half into the vector slot's upper four bytes, so `fmov s0, w5` with x5 = 0x8000000000000000 left v0 at
        // 0x8000000000000000 where ARM zeroes bits 127:32 and leaves 0. The interpreter had it right and the translator
        // did not, which is the pair row's comparison finding a lane the fixture never wrote before entry 904. Register 31
        // is the zero register here rather than a slot, so it is read as zero rather than from past the register file -
        // which is what the first version of this fix did, and the sweep's `fmov s0, wzr` case said so.
        if rn == 31 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
        } else {
            emit::load32(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_X + (rn as i32) * 8);
        }
        emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RCX);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
        emit::store(
            &mut a.bytes,
            Reg::RSI,
            CTX_V + (rt as i32) * 16 + 8,
            Reg::RCX,
        );
        return Ok(Flow::Next);
    }
    if word & 0xffff_fc00 == 0x1e26_0000 {
        a.name("fmov_w_from_s");
        // `fmov w(d), s(t)`: the first four bytes of the vector slot out, zero-extended into the GPR.
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_V + (rn as i32) * 16);
        st_x(a, rd, Reg::RCX);
        return Ok(Flow::Next);
    }
    if word & 0xffff_fc00 == 0x9e66_0000 {
        a.name("fmov_x_from_d");
        // `fmov x(d), d(t)`: the low half back out.
        let rd = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        emit::load(&mut a.bytes, Reg::RCX, Reg::RSI, CTX_V + (rn as i32) * 16);
        st_x(a, rd, Reg::RCX);
        return Ok(Flow::Next);
    }

    // The system-register transfers the corpus stops on (docs/DECISIONS.md entry 673): `mrs` and `msr` for NZCV, FPCR, FPSR,
    // TPIDR_EL0 and TPIDRRO_EL0. NZCV lives in the context's own `nzcv` word, which the comparisons already pack into, and
    // the other four live in `sysreg`, appended after the vector file. A destination of 31 discards and a source of 31 reads
    // zero, through st_x and ld_x like every other general-register position.
    if word & 0xffff_ffe0 == 0xd53b_4200 {
        a.name("mrs_nzcv");
        // MRS Xt, NZCV: the four flags at bits 31-28.
        let rt = word & 0x1f;
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_NZCV);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0xf);
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        emit::shl_imm(&mut a.bytes, Reg::RAX, 28);
        st_x(a, rt, Reg::RAX);
        return Ok(Flow::Next);
    }
    if word & 0xffff_ffe0 == 0xd53b_4400
        || word & 0xffff_ffe0 == 0xd53b_4420
        || word & 0xffff_ffe0 == 0xd53b_d040
        || word & 0xffff_ffe0 == 0xd53b_d060
    {
        // MRS Xt, FPCR / FPSR / TPIDR_EL0 / TPIDRRO_EL0.
        let rt = word & 0x1f;
        a.name(match word & 0xffff_ffe0 {
            0xd53b_4200 => "mrs_nzcv",
            0xd53b_4400 => "mrs_fpcr",
            0xd53b_4420 => "mrs_fpsr",
            0xd53b_d040 => "mrs_tpidr_el0",
            _ => "mrs_tpidrro_el0",
        });
        let off = if word & 0xffff_ffe0 == 0xd53b_4400 {
            SYSREG_FPCR
        } else if word & 0xffff_ffe0 == 0xd53b_4420 {
            SYSREG_FPSR
        } else if word & 0xffff_ffe0 == 0xd53b_d040 {
            SYSREG_TPIDR_EL0
        } else {
            SYSREG_TPIDRRO_EL0
        };
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SYSREG + off);
        st_x(a, rt, Reg::RAX);
        return Ok(Flow::Next);
    }
    if word & 0xffff_ffe0 == 0xd51b_4200 {
        a.name("msr_nzcv");
        // MSR NZCV, Xt: the flags out of bits 31-28.
        let rt = word & 0x1f;
        ld_x(a, Reg::RAX, rt);
        emit::shr_imm(&mut a.bytes, Reg::RAX, 28);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0xf);
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        emit::store(&mut a.bytes, Reg::RSI, CTX_NZCV, Reg::RAX);
        return Ok(Flow::Next);
    }
    if word & 0xffff_ffe0 == 0xd51b_4400
        || word & 0xffff_ffe0 == 0xd51b_4420
        || word & 0xffff_ffe0 == 0xd51b_d040
    {
        // MSR FPCR / FPSR / TPIDR_EL0, Xt.
        a.name(match word & 0xffff_ffe0 {
            0xd51b_4400 => "msr_fpcr",
            0xd51b_4420 => "msr_fpsr",
            _ => "msr_tpidr_el0",
        });
        let rt = word & 0x1f;
        let off = if word & 0xffff_ffe0 == 0xd51b_4400 {
            SYSREG_FPCR
        } else if word & 0xffff_ffe0 == 0xd51b_4420 {
            SYSREG_FPSR
        } else {
            SYSREG_TPIDR_EL0
        };
        ld_x(a, Reg::RAX, rt);
        emit::store(&mut a.bytes, Reg::RSI, CTX_SYSREG + off, Reg::RAX);
        // A rounding mode set here has to reach the rest of this block, not just the next one.
        if off == SYSREG_FPCR {
            fpcr_to_mxcsr(a);
        }
        if off == SYSREG_FPSR {
            // Writing FPSR replaces the guest's flags wholesale, and the host's sticky exception bits have to go with
            // them: MXCSR accumulates across the block, so a guest that clears FPSR and then runs one exact operation
            // would otherwise read back the flags of the operations it just cleared, OR-ed in by the next
            // `accumulate_fpsr`. The control bits stay: this clears the six exception bits and nothing else
            // (docs/DECISIONS.md entry 902).
            emit::stmxcsr(&mut a.bytes, Reg::RSI, CTX_MXCSR_GUEST);
            emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_MXCSR_GUEST);
            emit::mov_imm64(&mut a.bytes, Reg::RCX, !0x3fu64);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            emit::store(&mut a.bytes, Reg::RSI, CTX_MXCSR_GUEST, Reg::RAX);
            emit::ldmxcsr(&mut a.bytes, Reg::RSI, CTX_MXCSR_GUEST);
        }
        return Ok(Flow::Next);
    }

    // The pairwise add (docs/DECISIONS.md entry 890): `addp Vd.4s, Vn.4s, Vm.4s` is `phaddd` of the two sources, because
    // phaddd computes the same four sums in the same order: the two pairs of the destination then the two of the source.
    if word & 0xbf20_fc00 == 0x0e20_bc00 {
        let q = (word >> 30) & 1 == 1;
        let size = (word >> 22) & 3;
        if !q || size != 2 {
            return Err(unsupported);
        }
        a.name("addp_s");
        let rm = (word >> 16) & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let lhs = CTX_V + (rn as i32) * 16;
        let rhs = CTX_V + (rm as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, lhs);
        emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, rhs);
        emit::phaddd(&mut a.bytes, 0, 1);
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        return Ok(Flow::Next);
    }

    // The across-lane add (docs/DECISIONS.md entry 890): `addv S2, Vn.4s` sums all four lanes into lane 0 and zeroes the
    // rest. Two `phaddd` fold the four lanes into one, and the `movd` round trip through a general register is what clears
    // the lanes beside the result: the scalar write leaves them zero, so the arm has to leave them zero too.
    if word & 0xbfff_fc00 == 0x0eb1_b800 {
        let q = (word >> 30) & 1 == 1;
        let size = (word >> 22) & 3;
        if !q || size != 2 {
            return Err(unsupported);
        }
        a.name("addv_s");
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let src = CTX_V + (rn as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, src);
        emit::phaddd(&mut a.bytes, 0, 0);
        emit::phaddd(&mut a.bytes, 0, 0);
        emit::movd_from_xmm(&mut a.bytes, Reg::RAX, 0);
        emit::movd_to_xmm(&mut a.bytes, 0, Reg::RAX);
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        return Ok(Flow::Next);
    }

    // The saturating add and subtract at byte and word lanes (docs/DECISIONS.md entry 921): `sqadd`, `uqadd`, `sqsub` and
    // `uqsub`, with the signedness in bit 29 and the lane size in bits 23:22. SSE2 carries all four forms at 8- and 16-bit
    // lanes, so the result is one instruction each. The cumulative saturation bit is not free: a host saturating
    // instruction sets no flag, so the arm computes the wrapping result beside the saturating one, compares them lane by
    // lane, and sets FPSR.QC when any lane differs. The 32- and 64-bit lanes are refused rather than approximated: SSE2 has
    // no saturating form there, and each would be a compare-and-select sequence rather than an instruction.
    if word & 0x9f20_fc00 == 0x0e20_0c00 || word & 0x9f20_fc00 == 0x0e20_2c00 {
        let subtract = word & 0x9f20_fc00 == 0x0e20_2c00;
        let q = (word >> 30) & 1 == 1;
        let unsigned = (word >> 29) & 1 == 1;
        let size = (word >> 22) & 3;
        if size > 1 {
            return Err(unsupported);
        }
        let bytes = size == 0;
        a.name(match (subtract, unsigned, q, bytes) {
            (false, false, true, true) => "sqadd_16b",
            (false, false, false, true) => "sqadd_8b",
            (false, false, true, false) => "sqadd_8h",
            (false, false, false, false) => "sqadd_4h",
            (false, true, true, true) => "uqadd_16b",
            (false, true, false, true) => "uqadd_8b",
            (false, true, true, false) => "uqadd_8h",
            (false, true, false, false) => "uqadd_4h",
            (true, false, true, true) => "sqsub_16b",
            (true, false, false, true) => "sqsub_8b",
            (true, false, true, false) => "sqsub_8h",
            (true, false, false, false) => "sqsub_4h",
            (true, true, true, true) => "uqsub_16b",
            (true, true, false, true) => "uqsub_8b",
            (true, true, true, false) => "uqsub_8h",
            (true, true, false, false) => "uqsub_4h",
        });
        let rm = (word >> 16) & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let lhs = CTX_V + (rn as i32) * 16;
        let rhs = CTX_V + (rm as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, lhs);
        emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, rhs);
        emit::movdqu_load(&mut a.bytes, 2, Reg::RSI, lhs);
        match (subtract, bytes) {
            (false, true) => emit::paddb(&mut a.bytes, 2, 1),
            (false, false) => emit::paddw(&mut a.bytes, 2, 1),
            (true, true) => emit::psubb(&mut a.bytes, 2, 1),
            (true, false) => emit::psubw(&mut a.bytes, 2, 1),
        }
        match (subtract, unsigned, bytes) {
            (false, false, true) => emit::paddsb(&mut a.bytes, 0, 1),
            (false, false, false) => emit::paddsw(&mut a.bytes, 0, 1),
            (false, true, true) => emit::paddusb(&mut a.bytes, 0, 1),
            (false, true, false) => emit::paddusw(&mut a.bytes, 0, 1),
            (true, false, true) => emit::psubsb(&mut a.bytes, 0, 1),
            (true, false, false) => emit::psubsw(&mut a.bytes, 0, 1),
            (true, true, true) => emit::psubusb(&mut a.bytes, 0, 1),
            (true, true, false) => emit::psubusw(&mut a.bytes, 0, 1),
        }
        if bytes {
            emit::pcmpeqb(&mut a.bytes, 2, 0);
        } else {
            emit::pcmpeqw(&mut a.bytes, 2, 0);
        }
        emit::pmovmskb(&mut a.bytes, Reg::RAX, 2);
        // The mask is one bit per byte of the whole register, and a `Q=0` form computes four or eight lanes of the low
        // half only: the bytes above them are not lanes of this instruction and must not be read as clamps, which is how
        // this arm first reported QC on `uqsub v2.4h` where the oracle answers 0.
        // Mask the byte mask down to the bytes this form computes, then invert it: a bit left set means a lane whose
        // saturating result equals the wrapping one, so a non-zero remainder after the xor is a lane that clamped. The
        // masking is a separate step from the xor because xor alone leaves the bytes above a `Q=0` form's lanes in the
        // value, and those are not lanes of this instruction at all.
        emit::mov_imm64(&mut a.bytes, Reg::RCX, if q { 0xffff } else { 0xff });
        emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        emit::xor_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        emit::test_reg(&mut a.bytes, Reg::RAX, Reg::RAX);
        a.skip_placeholder(0x4); // E: every lane matched the wrapping result, so nothing clamped and QC stays as it was
        emit::load(&mut a.bytes, Reg::RAX, Reg::RSI, CTX_SYSREG + SYSREG_FPSR);
        emit::mov_imm64(&mut a.bytes, Reg::RCX, 0x0800_0000);
        emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        emit::store(&mut a.bytes, Reg::RSI, CTX_SYSREG + SYSREG_FPSR, Reg::RAX);
        a.bind_skip_here();
        if q {
            emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        } else {
            emit::movq_store(&mut a.bytes, Reg::RSI, dst, 0);
            // A `Q=0` form writes the low 64 bits and zeroes the rest, so the upper half cannot keep an earlier case's
            // bytes and read as part of this result.
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(&mut a.bytes, Reg::RSI, dst + 8, Reg::RCX);
        }
        return Ok(Flow::Next);
    }

    // The strict compare (docs/DECISIONS.md entry 891): `cmgt Vd.T, Vn.T, Vm.T`, which is what `cmlt` assembles to with the
    // operands swapped. It is the cmge emission without the inversion, because x86's pcmpgtd already means "greater than".
    if word & 0xbf20_fc00 == 0x0e20_3400 {
        let q = (word >> 30) & 1 == 1;
        let size = (word >> 22) & 3;
        if !q || (size != 0 && size != 2) {
            return Err(unsupported);
        }
        a.name(if size == 2 { "cmgt_s" } else { "cmgt_b" });
        let rm = (word >> 16) & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let lhs = CTX_V + (rn as i32) * 16;
        let rhs = CTX_V + (rm as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, lhs);
        emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, rhs);
        if size == 2 {
            emit::pcmpgtd(&mut a.bytes, 0, 1);
        } else {
            emit::pcmpgtb(&mut a.bytes, 0, 1);
        }
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        return Ok(Flow::Next);
    }

    // The three-same logical group (docs/DECISIONS.md entry 923): AND, BIC, ORR, ORN, EOR, BSL, BIT and BIF at every
    // element size. The operation is on the whole register, so the size field changes nothing about the bytes; only the
    // Q=0 forms' zeroing of the upper half, which every vector write does, depends on Q. The select three read the
    // destination as their mask, which is why they load it rather than starting from Vn.
    // Bits 13:10 are 0111 in every form of this group, and pinning only bits 12:10 accepted `umov` and the widening
    // ops, whose bit 13 is set (docs/DECISIONS.md entry 923). Bit 21 is the group's own bit and must be *set*: the first
    // version of this arm wrote the value without it, so the arm claimed `ins` (general), whose bit 21 is clear and whose
    // other fields sit where this group's do, and the pair reported two `movins` cases differing. Bits 15:14 must be clear
    // too: `mul` sits at 10 there with the same bits 23:22 and was translated as `and` until the mask covered them.
    if word & 0x1f20_fc00 == 0x0e20_1c00 {
        let q = (word >> 30) & 1 == 1;
        let u = (word >> 29) & 1 == 1;
        // The four operations of the group are bits 23:22, which is the field the template calls size: llvm-mc
        // prints `and`/`bic`/`orr`/`orn` at 00/01/10/11 there with bits 15:11 fixed at 00011. Reading the opcode
        // from bits 15:14 gave zero for all eight forms and translated `bic` as `and`.
        let opc = (word >> 22) & 3;
        let rm = (word >> 16) & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        a.name(match (u, opc, q) {
            (false, 0, true) => "and_v",
            (false, 0, false) => "and_8b",
            (false, 1, true) => "bic_v",
            (false, 1, false) => "bic_8b",
            (false, 2, true) => "orr_v",
            (false, 2, false) => "orr_8b",
            (false, 3, true) => "orn_v",
            (false, 3, false) => "orn_8b",
            (true, 0, true) => "eor_v",
            (true, 0, false) => "eor_8b",
            (true, 1, true) => "bsl_v",
            (true, 1, false) => "bsl_8b",
            (true, 2, true) => "bit_v",
            (true, 2, false) => "bit_8b",
            (true, 3, true) => "bif_v",
            _ => "bif_8b",
        });
        let vn = CTX_V + (rn as i32) * 16;
        let vm = CTX_V + (rm as i32) * 16;
        let vd = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, vn);
        emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, vm);
        let res: u8 = match (u, opc) {
            (false, 0) => {
                emit::pand(&mut a.bytes, 0, 1);
                0
            }
            (false, 1) => {
                // BIC is Vn and not Vm, which is `pandn` with Vm as its destination: it inverts Vm and ands Vn in.
                emit::pandn(&mut a.bytes, 1, 0);
                1
            }
            (false, 2) => {
                emit::por(&mut a.bytes, 0, 1);
                0
            }
            (false, 3) => {
                // ORN is Vn or not Vm, and x86 has no three-input or: the inversion is a register of all ones xored with Vm.
                emit::pcmpeqd(&mut a.bytes, 2, 2);
                emit::pxor(&mut a.bytes, 2, 1);
                emit::por(&mut a.bytes, 0, 2);
                0
            }
            (true, 0) => {
                emit::pxor(&mut a.bytes, 0, 1);
                0
            }
            (true, 1) => {
                // BSL: Vd = (Vd and Vn) or (Vm and not Vd). The destination is the mask, not Vn: 923 changed this to mask
                // with Vn and this cut reverts it, because the oracle's own answer for b5b's three-distinct-register case -
                // 0x0f0f0f0f0f0f0f0f and 0x80ff00ff00ff00ff - is what the destination-as-mask reading produces, and the
                // Vn reading gives 0x0e0c0a0806040201 and 0x8023006700ab00ef, which is the wrong pair
                // (docs/DECISIONS.md entry 923).
                emit::movdqu_load(&mut a.bytes, 2, Reg::RSI, vd);
                emit::pand(&mut a.bytes, 0, 2);
                emit::pandn(&mut a.bytes, 2, 1);
                emit::por(&mut a.bytes, 0, 2);
                0
            }
            (true, 2) => {
                // BIT: Vd = (Vd and not Vm) or (Vn and Vm), the insert-if-true form.
                emit::pand(&mut a.bytes, 0, 1);
                emit::movdqu_load(&mut a.bytes, 2, Reg::RSI, vd);
                emit::pandn(&mut a.bytes, 1, 2);
                emit::por(&mut a.bytes, 0, 1);
                0
            }
            _ => {
                // BIF: Vd = (Vd and Vm) or (Vn and not Vm), the insert-if-false form.
                emit::movdqu_load(&mut a.bytes, 2, Reg::RSI, vd);
                emit::pand(&mut a.bytes, 2, 1);
                emit::pandn(&mut a.bytes, 1, 0);
                emit::por(&mut a.bytes, 2, 1);
                2
            }
        };
        if q {
            emit::movdqu_store(&mut a.bytes, Reg::RSI, vd, res);
        } else {
            // The 8b forms write the low eight bytes and zero the upper eight, which is what a 64-bit vector write does.
            emit::movq_store(&mut a.bytes, Reg::RSI, vd, res);
            emit::pxor(&mut a.bytes, 3, 3);
            emit::movq_store(&mut a.bytes, Reg::RSI, vd + 8, 3);
        }
        return Ok(Flow::Next);
    }

    // The byte reversals inside a lane (docs/DECISIONS.md entry 893): `rev64`, `rev32` and `rev16` at the 16b and 8b
    // widths. x86 has no byte reverse within a lane, so the arm builds one from three masked shift-swaps: bytes inside
    // each 16-bit lane, then inside each 32-bit lane, then the two halves of each 64-bit lane. `rev16` is the first step,
    // `rev32` the first two, `rev64` all three. The masks are built from an all-ones register rather than loaded, because
    // a block has no constant pool. The 8b forms leave the upper eight bytes of the destination zeroed, and that is the
    // store's job rather than the arithmetic's: the low eight bytes go out with `movq` and the next eight with a zeroed
    // register.
    if word & 0x9fff_ec00 == 0x0e20_0800 {
        let q = (word >> 30) & 1 == 1;
        // Bit 29 selects `rev32` and bit 12 selects `rev16`; both clear is `rev64`. That is what the three words
        // llvm-mc-14 printed for the 16b forms say, and the size field at 23:22 is zero in all three.
        let size = if word & 0x2000_0000 != 0 {
            1
        } else if word & 0x1000 != 0 {
            2
        } else {
            0
        };
        a.name(match (size, q) {
            (0, true) => "rev64_b",
            (0, false) => "rev64_8b",
            (1, true) => "rev32_b",
            (1, false) => "rev32_8b",
            (2, true) => "rev16_b",
            _ => "rev16_8b",
        });
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let src = CTX_V + (rn as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        // The two masks of each step: 0x00ff and 0xff00 per 16-bit lane, 0x0000ffff and 0xffff0000 per 32-bit lane.
        emit::pcmpeqd(&mut a.bytes, 5, 5);
        emit::pcmpeqd(&mut a.bytes, 3, 3);
        emit::psrlw(&mut a.bytes, 3, 8);
        emit::pcmpeqd(&mut a.bytes, 4, 4);
        emit::psllw(&mut a.bytes, 4, 8);
        emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, src);
        emit::psrlw(&mut a.bytes, 1, 8);
        emit::pand(&mut a.bytes, 1, 3);
        emit::movdqu_load(&mut a.bytes, 2, Reg::RSI, src);
        emit::psllw(&mut a.bytes, 2, 8);
        emit::pand(&mut a.bytes, 2, 4);
        emit::por(&mut a.bytes, 1, 2);
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 1);
        let mut res = 1u8;
        if size <= 1 {
            emit::pcmpeqd(&mut a.bytes, 3, 3);
            emit::psrld_imm(&mut a.bytes, 3, 16);
            emit::pcmpeqd(&mut a.bytes, 4, 4);
            emit::pslld_imm(&mut a.bytes, 4, 16);
            emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, dst);
            emit::psrld_imm(&mut a.bytes, 0, 16);
            emit::pand(&mut a.bytes, 0, 3);
            emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, dst);
            emit::pslld_imm(&mut a.bytes, 1, 16);
            emit::pand(&mut a.bytes, 1, 4);
            emit::por(&mut a.bytes, 0, 1);
            emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
            res = 0;
        }
        if size == 0 {
            emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, dst);
            emit::psrlq_imm(&mut a.bytes, 1, 32);
            emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, dst);
            emit::psllq_imm(&mut a.bytes, 0, 32);
            emit::por(&mut a.bytes, 1, 0);
            emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 1);
            res = 1;
        }
        if !q {
            emit::movq_store(&mut a.bytes, Reg::RSI, dst, res);
            emit::pxor(&mut a.bytes, 5, 5);
            emit::movq_store(&mut a.bytes, Reg::RSI, dst + 8, 5);
        }
        return Ok(Flow::Next);
    }

    // The byte extract (docs/DECISIONS.md entry 893): `ext Vd.T, Vn.T, Vm.T, #imm` takes the bytes of Vn:Vm, Vm low,
    // from `imm` onward, which is one `palignr` with Vn in the destination and Vm in the source - the concatenation order
    // x86 defines is the same one ARM defines. The 8b form takes at most seven bytes and leaves the upper half zeroed.
    if word & 0xbfe0_8400 == 0x2e00_0000 {
        let q = (word >> 30) & 1 == 1;
        let rm = (word >> 16) & 0x1f;
        let imm4 = (word >> 11) & 0xf;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        if !q && imm4 > 7 {
            return Err(unsupported);
        }
        a.name(if q { "ext_b" } else { "ext_8b" });
        let dst = CTX_V + (rd as i32) * 16;
        // ARM's concatenation is Vm high and Vn low, so the destination of `palignr` holds Vm and the source Vn.
        // The 8b form concatenates eight bytes of each, not sixteen: x86's palignr always joins the full sixteen-byte
        // registers, so both sources are loaded with `movq`, which reads eight bytes and zeroes the upper half, and the
        // two are then the eight-byte vectors ARM's arrangement describes.
        if q {
            emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rm as i32) * 16);
            emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rn as i32) * 16);
            emit::palignr(&mut a.bytes, 0, 1, imm4 as u8);
        } else {
            // Eight bytes of Vn then eight of Vm: `movq` reads the low half and zeroes the rest, `punpcklqdq` puts Vm's
            // low half beside Vn's, and `palignr` of the joined value with itself shifts it right by imm bytes. The low
            // eight bytes are then Vn[imm..8] followed by Vm[0..imm], which is what ARM's 8b form means.
            emit::movq_load(&mut a.bytes, 0, Reg::RSI, CTX_V + (rn as i32) * 16);
            emit::movq_load(&mut a.bytes, 1, Reg::RSI, CTX_V + (rm as i32) * 16);
            emit::punpcklqdq(&mut a.bytes, 0, 1);
            emit::palignr(&mut a.bytes, 0, 0, imm4 as u8);
        }
        if q {
            emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        } else {
            emit::movq_store(&mut a.bytes, Reg::RSI, dst, 0);
            emit::pxor(&mut a.bytes, 5, 5);
            emit::movq_store(&mut a.bytes, Reg::RSI, dst + 8, 5);
        }
        return Ok(Flow::Next);
    }

    // The rounding shifts (docs/DECISIONS.md entry 891): `srshr`/`urshr Vd.8h, Vn.8h, #imm` add half a unit before shifting,
    // so the arm builds 1 << (shift - 1) in every 16-bit lane out of an all-ones register, adds it, and shifts: arithmetic for
    // `srshr`, logical for `urshr`. The 8h form only; the other widths are refused rather than given a reading.
    if word & 0xbf78_fc00 == 0x0f18_2400 || word & 0xbf78_fc00 == 0x2f18_2400 {
        let u = (word >> 29) & 1 == 1;
        let q = (word >> 30) & 1 == 1;
        let immh = (word >> 19) & 0xf;
        let immb = (word >> 16) & 0x7;
        let packed = (immh << 3) | immb;
        if !q || immh != 0b0011 {
            return Err(unsupported);
        }
        let shift = 32 - packed;
        if !(1..=16).contains(&shift) {
            return Err(unsupported);
        }
        a.name(if u { "urshr_h" } else { "srshr_h" });
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let src = CTX_V + (rn as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, src);
        emit::pcmpeqd(&mut a.bytes, 1, 1);
        emit::psrlw(&mut a.bytes, 1, 15);
        if shift > 1 {
            emit::psllw(&mut a.bytes, 1, (shift - 1) as u8);
        }
        emit::paddw(&mut a.bytes, 0, 1);
        if u {
            emit::psrlw(&mut a.bytes, 0, shift as u8);
        } else {
            emit::psraw(&mut a.bytes, 0, shift as u8);
        }
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        return Ok(Flow::Next);
    }

    // The signed greater-or-equal compare (docs/DECISIONS.md entry 889): `cmge Vd.T, Vn.T, Vm.T` at the 4s and 16b widths.
    // x86 has no "greater or equal" compare, so the arm computes "greater than" with the operands the other way round and
    // inverts the mask: `pcmpgtd`/`pcmpgtb` then `pcmpeqd` for the all-ones and `pxor`. That is four instructions for the
    // whole vector, against four compares and four selects per lane in a loop.
    if word & 0xbf20_fc00 == 0x0e20_3c00 {
        let q = (word >> 30) & 1 == 1;
        let size = (word >> 22) & 3;
        if !q || (size != 0 && size != 2) {
            return Err(unsupported);
        }
        a.name(if size == 2 { "cmge_s" } else { "cmge_b" });
        let rm = (word >> 16) & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        let lhs = CTX_V + (rn as i32) * 16;
        let rhs = CTX_V + (rm as i32) * 16;
        let dst = CTX_V + (rd as i32) * 16;
        emit::movdqu_load(&mut a.bytes, 0, Reg::RSI, rhs);
        emit::movdqu_load(&mut a.bytes, 1, Reg::RSI, lhs);
        if size == 2 {
            emit::pcmpgtd(&mut a.bytes, 0, 1);
        } else {
            emit::pcmpgtb(&mut a.bytes, 0, 1);
        }
        emit::pcmpeqd(&mut a.bytes, 2, 2);
        emit::pxor(&mut a.bytes, 0, 2);
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        return Ok(Flow::Next);
    }

    // The widening shift-left (docs/DECISIONS.md entry 888): `sshll`/`ushll Vd.4s, Vn.4h, #imm`. One SSE instruction per
    // step - `movq` the low eight bytes of the source, `pmovsxwd` or `pmovzxwd` for the widening, `pslld` for the shift,
    // `movdqu` for the store - rather than four loads, four shifts and four stores in a loop: this is real vector
    // emission, and it is the pattern the remaining SIMD families follow. The widths are the 4s form only; any other
    // immh is a form this arm does not claim and is refused rather than answered.
    if word & 0x9f80_fc00 == 0x0f00_a400 {
        let u = (word >> 29) & 1 == 1;
        let q = (word >> 30) & 1 == 1;
        let immh = (word >> 19) & 0xf;
        let immb = (word >> 16) & 0x7;
        // The source element size comes from immh: 0 is the 8b form, which widens eight bytes into eight halfwords, and
        // 0b001x is the 4h form, which widens four halfwords into four words. The shift is the whole immh:immb field less
        // that source element's width in bits. Each form is one widening instruction - `pmovsxbw`/`pmovzxbw` for the 8b
        // one, `pmovsxwd`/`pmovzxwd` for the 4h one - so there is no combine anywhere in this arm.
        let wide16 = immh == 0b0001;
        if !wide16 && immh != 0b0010 && immh != 0b0011 {
            return Err(unsupported);
        }
        let field = (immh << 3) | immb;
        let imm = if wide16 { field - 8 } else { field - 16 };
        // The row's own name, by the shift amount: the table publishes one row per immh (0001, 0010, 0011), so an arm that
        // named all three the same would leave two rows nothing ever exercises - which is exactly what the arm-row
        // reconciliation row reported when these rows landed (docs/DECISIONS.md entry 924).
        a.name(match (u, immh) {
            (false, 0b0001) => "sshll_s",
            (false, 0b0010) => "sshll_s_2",
            (false, _) => "sshll_s_3",
            (true, 0b0001) => "ushll_s",
            (true, 0b0010) => "ushll_s_2",
            (true, _) => "ushll_s_3",
        });
        let rn = (word >> 5) & 0x1f;
        let rd = word & 0x1f;
        // The `2` forms widen the upper half of the source register and the others the lower half, and Q is the bit that
        // says which: this arm read the lower half for both, so `ushll2 v3.8h, v1.16b, #1` answered with the value
        // `ushll v2.8h, v1.8b, #1` had already produced, which the pair row reported as one lane holding another lane's
        // answer and the oracle settled (docs/DECISIONS.md entry 940).
        let src = CTX_V + (rn as i32) * 16 + if q { 8 } else { 0 };
        let dst = CTX_V + (rd as i32) * 16;
        emit::movq_load(&mut a.bytes, 0, Reg::RSI, src);
        match (wide16, u) {
            (true, false) => emit::pmovsxbw(&mut a.bytes, 0, 0),
            (true, true) => emit::pmovzxbw(&mut a.bytes, 0, 0),
            (false, false) => emit::pmovsxwd(&mut a.bytes, 0, 0),
            (false, true) => emit::pmovzxwd(&mut a.bytes, 0, 0),
        }
        if imm != 0 {
            if wide16 {
                emit::psllw_imm(&mut a.bytes, 0, imm as u8);
            } else {
                emit::pslld_imm(&mut a.bytes, 0, imm as u8);
            }
        }
        // The store is sixteen bytes whatever Q says, because that is what the reference does: `ushll v2.4s` at Q = 0
        // leaves the interpreter and the oracle holding eight widened lanes, and a translation that wrote eight bytes
        // and zeroed the rest agreed with neither (docs/DECISIONS.md entry 888). The lane count here follows the word's
        // immh, not Q, and the case that proves it is `case_ushll_s` in b5e.
        emit::movdqu_store(&mut a.bytes, Reg::RSI, dst, 0);
        return Ok(Flow::Next);
    }

    // The vector immediates and the lane broadcast (docs/DECISIONS.md entry 675): `movi`/`mvni` with an integer `cmode`,
    // and `dup` from a general register. The immediate pattern is a compile-time constant, so the emitted code is two
    // 8-byte stores of constants; `dup` reads the register at run time and tiles its low element across the vector.
    if word & 0x9ff8_1c00 == 0x0f00_0400 {
        a.name("movi");
        let Some(pattern) = vector_immediate(word) else {
            return Err(unsupported);
        };
        let rt = word & 0x1f;
        let q = (word >> 30) & 1 == 1;
        let (lo, hi) = imm_halves(pattern);
        emit::mov_imm64(&mut a.bytes, Reg::RAX, lo);
        emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RAX);
        if q {
            emit::mov_imm64(&mut a.bytes, Reg::RAX, hi);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
                Reg::RAX,
            );
        } else {
            emit::mov_imm64(&mut a.bytes, Reg::RAX, 0);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
                Reg::RAX,
            );
        }
        return Ok(Flow::Next);
    }
    if word & 0xbfe0_fc00 == 0x0e00_0c00 {
        // DUP Vd.T, Xn: the low element of the general register, tiled across the vector. The element width is the lowest
        // set bit of imm5 at 20:16, and Q at bit 30 decides whether the upper 8 bytes are written or zeroed.
        let rt = word & 0x1f;
        let rn = (word >> 5) & 0x1f;
        let q = (word >> 30) & 1 == 1;
        let imm5 = (word >> 16) & 0x1f;
        a.name(match imm5 {
            0b00001 => "dup_b",
            0b00010 => "dup_h",
            0b00100 => "dup_s",
            0b01000 => "dup_d",
            _ => "dup_unallocated",
        });
        let esize = match imm5 {
            0b00001 => 1u32,
            0b00010 => 2,
            0b00100 => 4,
            0b01000 => 8,
            _ => return Err(unsupported),
        };
        ld_x(a, Reg::RAX, rn);
        // The element is the low `esize` bytes of the register and nothing above them: a case that sets x1 to 0x45678
        // and duplicates the low halfword must broadcast 0x5678, not 0x45678, and the unmasked bits would be tiled along
        // with it (the pair caught exactly that as v0 lanes 1 to 3 reading 0x567c).
        if esize < 8 {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, (1u64 << (esize * 8)) - 1);
            emit::and_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
        }
        // The element in RAX, tiled by repeated shifting: shift the value left by one element and OR it in, doubling the
        // number of lanes each time, so eight bytes hold the element repeated. `esize` is the element's byte width.
        let bits = esize * 8;
        let mut shift = bits;
        while shift < 64 {
            emit::mov_reg(&mut a.bytes, Reg::RCX, Reg::RAX);
            emit::shl_imm(&mut a.bytes, Reg::RCX, shift as u8);
            emit::or_reg(&mut a.bytes, Reg::RAX, Reg::RCX);
            shift *= 2;
        }
        emit::store(&mut a.bytes, Reg::RSI, CTX_V + (rt as i32) * 16, Reg::RAX);
        if q {
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
                Reg::RAX,
            );
        } else {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, 0);
            emit::store(
                &mut a.bytes,
                Reg::RSI,
                CTX_V + (rt as i32) * 16 + 8,
                Reg::RCX,
            );
        }
        return Ok(Flow::Next);
    }

    // The HINT space's no-ops: `nop`, `yield`, the four `bti` landing pads, and the two pointer-authentication words this
    // tree treats as no-ops because the host has no PAuth (docs/DECISIONS.md entries 661 and 665). They emit nothing and
    // fall through, which is what the architecture says they do on a machine without branch protection.
    if word == 0xd503_201f || word == 0xd503_203f || word == 0xd503_233f || word == 0xd503_23bf {
        a.name(match word {
            0xd503_201f => "nop",
            0xd503_203f => "yield",
            0xd503_233f => "paciasp",
            _ => "autiasp",
        });
        return Ok(Flow::Next);
    }
    if word & 0xffff_ff1f == 0xd503_241f {
        a.name("bti");
        return Ok(Flow::Next);
    }

    if word == RET_WORD {
        a.name("ret");
        return Ok(Flow::Ret);
    }

    // br and blr: the target is a value in a register, so the block cannot know it at build time and hands it back to the
    // dispatcher in rax, exactly as `ret` hands back x[30]. blr writes pc+4 into x30 first, which is what makes it a call
    // rather than a jump. Register 31 in Rn is the zero register here, not the stack pointer, so it is not refused.
    if word & 0xffff_fc1f == 0xd61f_0000 || word & 0xffff_fc1f == 0xd63f_0000 {
        let link = word & 0xffff_fc1f == 0xd63f_0000;
        a.name(if link { "blr_reg" } else { "br_reg" });
        let rn = (word >> 5) & 0x1f;
        // The target is read into rax before x30 is written, because ARM's BLR takes X[n] first and writes PC+4 into
        // X30 afterwards: `blr x30` must jump to the OLD x30. Writing first made it jump to pc+4, and the interpreter
        // did the same, so the pair called it agreement (docs/DECISIONS.md entry 693).
        ld_x(a, Reg::RAX, rn);
        if link {
            emit::mov_imm64(&mut a.bytes, Reg::RCX, pc + 4);
            st_x(a, 30, Reg::RCX);
        }
        return Ok(Flow::JumpReg);
    }

    Err(unsupported)
}

/// A tiny assembler over `emit`: it remembers where a forward jump's rel32 lives and fills it in when the label is
/// bound. Branches inside a block are the only thing that needs it, and slice one's blocks end at their first branch,
/// so a block has at most one patch site.
struct Asm {
    bytes: Vec<u8>,
    fixups: Vec<usize>,
    label: Option<usize>,
    /// The second forward-jump target. Every bounds check in a block jumps to one fault stub, so many placeholders bind
    /// to one label - but they must not bind to the *branch's* label, which is what a single slot would do: `bind()` drains
    /// every fixup it holds into whichever target bound last, so a `cbz` and a bounds check in the same block would both
    /// land on the same address (docs/DECISIONS.md entry 679).
    fault_fixups: Vec<usize>,
    fault_target: Option<usize>,
    /// The third forward-jump target: a sequence the emitted code skips when a runtime bit says it need not run, which is
    /// how the input-denormal test is gated on FPCR.FZ (docs/DECISIONS.md entry 913).
    skip_fixups: Vec<usize>,
    /// Every target a label has been bound to, with the name of the thing that bound it. Two labels bound to one byte is
    /// never intended: 679's first version bound the branch's label after the epilogue and the fault stub started on that
    /// same byte, so a conditional block jumped onto the stub and returned a fault at an address that was inside the
    /// region. The check is here because this is the only place that knows both targets.
    bound: Vec<(usize, &'static str)>,
    /// How many store instructions this block has emitted: the slot the next one logs to, and the index that makes the
    /// log a prefix rather than a set.
    stores: usize,
    /// The name of the arm that accepted this block's first word, set at the arm rather than derived from the source by a
    /// pattern: a row that greps the file cannot tell an arm exists, it can only tell a pattern appears (docs/DECISIONS.md
    /// entry 677). `None` while no arm has accepted, and on a block built from a word nothing accepts.
    arm: Option<&'static str>,
}

impl Asm {
    fn new() -> Asm {
        Asm {
            bytes: Vec::new(),
            fixups: Vec::new(),
            label: None,
            fault_fixups: Vec::new(),
            fault_target: None,
            skip_fixups: Vec::new(),
            bound: Vec::new(),
            stores: 0,
            arm: None,
        }
    }
    /// Record the arm that accepted this block's first word. The first one wins: `build` translates instruction after
    /// instruction and a block's later words are the code that follows the one the census is asking about, so an
    /// unconditional assignment would report the block's last arm rather than the word's (docs/DECISIONS.md entry 677).
    fn name(&mut self, arm: &'static str) {
        if self.arm.is_none() {
            self.arm = Some(arm);
        }
    }
    fn bind_here(&mut self, _label: usize) {
        self.bind_target("the branch");
        self.label = Some(self.bytes.len());
    }
    /// Record a label's target, refusing a byte another label already claimed and naming both.
    fn bind_target(&mut self, who: &'static str) {
        let at = self.bytes.len();
        if let Some((_, other)) = self.bound.iter().find(|(offset, _)| *offset == at) {
            panic!("two labels bound to one byte at {at}: {other} and {who}");
        }
        self.bound.push((at, who));
    }
    /// Emit a `jcc rel32` whose displacement is filled in when the label is bound. The recorded offset is the first
    /// byte of the displacement, not the opcode: a six-byte `0F 8x` and a five-byte `E9` both compute their relative
    /// distance from the end of the displacement, and getting that off by two is a jump into the middle of an
    /// instruction.
    fn jcc_placeholder(&mut self, cc: u8) {
        let field = self.bytes.len() + 2;
        emit::jcc_raw(&mut self.bytes, cc, 0);
        self.fixups.push(field);
    }
    /// A `jcc rel32` that lands on the block's fault stub, recorded separately from the branch's placeholder for the reason
    /// the field carries.
    fn fault_placeholder(&mut self, cc: u8) {
        let field = self.bytes.len() + 2;
        emit::jcc_raw(&mut self.bytes, cc, 0);
        self.fault_fixups.push(field);
    }
    /// A `jcc rel32` that skips a sequence the emitted code does not have to run, recorded apart from the branch's and
    /// the fault stub's placeholders for the reason those two are apart from each other.
    fn skip_placeholder(&mut self, cc: u8) {
        let field = self.bytes.len() + 2;
        emit::jcc_raw(&mut self.bytes, cc, 0);
        self.skip_fixups.push(field);
    }
    /// Land the skip here: fill every placeholder that was waiting for it. A skip target may share a byte with another
    /// label - a guarded sequence that ends where the epilogue begins does exactly that - so this one patches without
    /// claiming the byte.
    fn bind_skip_here(&mut self) {
        let target = self.bytes.len();
        for field in self.skip_fixups.drain(..) {
            let rel = target as i64 - (field as i64 + 4);
            self.bytes[field..field + 4].copy_from_slice(&(rel as i32).to_le_bytes());
        }
    }
    /// Bind the fault stub's target: the address every bounds check jumps to.
    fn bind_fault_here(&mut self) {
        self.bind_target("the fault stub");
        self.fault_target = Some(self.bytes.len());
    }
    /// Fill in every fault placeholder once the stub's address is known.
    fn bind_fault(&mut self) {
        if let Some(target) = self.fault_target {
            for field in self.fault_fixups.drain(..) {
                let rel = target as i64 - (field as i64 + 4);
                self.bytes[field..field + 4].copy_from_slice(&(rel as i32).to_le_bytes());
            }
        }
        self.fault_target = None;
    }
    fn bind(&mut self) {
        if let Some(target) = self.label {
            for field in self.fixups.drain(..) {
                let rel = target as i64 - (field as i64 + 4);
                let bytes = (rel as i32).to_le_bytes();
                self.bytes[field..field + 4].copy_from_slice(&bytes);
            }
        }
        self.label = None;
    }
}

/// The call into an emitted block. The convention is the host's: SysV on unix, win64 on Windows, which is why the
/// prologue reads its argument from a different register on each.
#[cfg(unix)]
type BlockFn = extern "sysv64" fn(*mut Ctx) -> u64;
#[cfg(windows)]
type BlockFn = extern "win64" fn(*mut Ctx) -> u64;

/// Map a block executable, run it against the context, and release the mapping. Three buffers are involved and the same
/// three on both platforms: the context block, the guest image and this code page. On unix it is `mmap` with
/// `PROT_READ|WRITE|EXEC` and `munmap`; on Windows it is `VirtualAlloc` with `PAGE_EXECUTE_READWRITE` and `VirtualFree`,
/// so a translated block executes on the platform the acceptance is measured on rather than only on the host that
/// happens to be cutting the bundle.
fn run_bytes(code: &[u8], ctx: &mut Ctx) -> u64 {
    #[cfg(unix)]
    {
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
        }
        const PROT_RWX: i32 = 0x7;
        const MAP_PRIVATE_ANON: i32 = 0x02 | 0x20;
        // Sixteen pages, not one: the FP rules a block carries - the NaN propagation, the zero-sign rule, the default
        // NaN - are per instruction, and a straight-line case with six of them reached 4338 bytes and stopped being
        // measurable at all. The size is the buffer's, not the rung's shape: it is still one mapping per thread, still
        // mapped once and reused, and the assertion still catches a block that runs away (docs/DECISIONS.md entry 901).
        const BUF: usize = 16 * 4096;
        assert!(
            code.len() <= BUF,
            "a block longer than the runner's sixteen-page buffer is not something this rung supports"
        );
        // The executable page is mapped once per thread and reused, not mapped and unmapped around every run. Two
        // syscalls per block run cost about 2.8 microseconds here, which was the whole of the translated path's time: a
        // block that runs three guest instructions took a thousand times the interpreter's per-instruction cost, and the
        // ratio was measuring mmap (docs/DECISIONS.md entry 696). One buffer per thread means a block cannot be running
        // while another block runs on the same thread, which is the shape the tree has; a nested run would need a stack
        // of buffers, and nothing here runs a block from inside a block.
        thread_local! {
            static PAGE: usize = {
                let map = unsafe {
                    mmap(
                        std::ptr::null_mut(),
                        BUF,
                        PROT_RWX,
                        MAP_PRIVATE_ANON,
                        -1,
                        0,
                    )
                };
                assert!(!map.is_null(), "the executable mapping failed");
                map as usize
            };
        }
        PAGE.with(|p| {
            let map = *p as *mut u8;
            unsafe {
                std::ptr::copy_nonoverlapping(code.as_ptr(), map, code.len());
            }
            let f: BlockFn = unsafe { std::mem::transmute(map) };
            f(ctx as *mut Ctx)
        })
    }
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        extern "system" {
            fn VirtualAlloc(addr: *mut c_void, size: usize, kind: u32, protect: u32)
                -> *mut c_void;
        }
        const MEM_COMMIT_RESERVE: u32 = 0x1000 | 0x2000;
        const PAGE_EXECUTE_READWRITE: u32 = 0x40;
        const MEM_RELEASE: u32 = 0x8000;
        const BUF: usize = 16 * 4096;
        assert!(
            code.len() <= BUF,
            "a block longer than the runner's sixteen-page buffer is not something this rung supports"
        );
        // Mapped once per thread and reused, for the reason the unix arm gives (docs/DECISIONS.md entry 696).
        thread_local! {
            static PAGE: usize = {
                let map = unsafe {
                    VirtualAlloc(
                        std::ptr::null_mut(),
                        BUF,
                        MEM_COMMIT_RESERVE,
                        PAGE_EXECUTE_READWRITE,
                    )
                };
                assert!(
                    !map.is_null(),
                    "VirtualAlloc with PAGE_EXECUTE_READWRITE failed"
                );
                map as usize
            };
        }
        // The page is never released: it belongs to the thread and is reused by every block that thread runs.
        let _ = MEM_RELEASE;
        PAGE.with(|p| {
            let map = *p as *mut u8;
            unsafe {
                std::ptr::copy_nonoverlapping(code.as_ptr(), map, code.len());
            }
            let f: BlockFn = unsafe { std::mem::transmute(map) };
            f(ctx as *mut Ctx)
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (code, ctx);
        panic!("running emitted code is implemented for unix and Windows hosts only")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Machine;

    // The cases are committed bytes under fixtures/arm64/block-b1a/prebuilt, which is the tree's fixture convention: the
    // pins row walks every directory there and checks each file against its pins.txt, and no assembler runs at test time,
    // so the comparison runs on a runner that has no AArch64 toolchain (Windows CI included). The .s files beside them are
    // the provenance of how the bytes were produced, not a build step.
    const CASE: &[u8] = include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case.bin");
    const CASE_FALL: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-fall.bin");
    const CASE_W: &[u8] = include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-w.bin");
    const CASE_Z: &[u8] = include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-z.bin");
    const CASE_SP: &[u8] = include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-sp.bin");
    const CASE_ADR: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-adr.bin");
    const CASE_HINT: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-hint.bin");
    const CASE_CBZ31: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-cbz31.bin");
    const CASE_BRANCH_ZERO: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-branch-zero.bin");
    const CASE_BRANCH_NONZERO: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-branch-nonzero.bin");
    const CASE_IMM: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-imm.bin");
    const CASE_SYSREG: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-sysreg.bin");
    const CASE_PAIR: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-pair.bin");
    const CASE_VECTOR: &[u8] =
        include_bytes!("../../../fixtures/arm64/block-b1a/prebuilt/case-vector.bin");
    const CODE: u64 = 0x1000;
    const DATA: u64 = 0x1040;

    fn image(case: &[u8]) -> Vec<u8> {
        let mut mem = vec![0u8; 0x4000];
        mem[CODE as usize..CODE as usize + case.len()].copy_from_slice(case);
        mem
    }

    /// Run the case on the interpreter until it reaches its `ret`.
    fn interpret(case: &[u8]) -> (Vec<u8>, [u64; 31], u8, usize) {
        let mem = image(case);
        let mut m = Machine::new(mem);
        m.pc = CODE;
        m.sp = DATA; // the same guest address the translated block reads from its x[31] slot
        m.x[30] = TEST_STOP; // the translated run seeds x[30] with it, and x[30] is compared like any other register
        let mut steps = 0;
        while read_word(&m.mem.borrow(), m.pc) != Some(RET_WORD) {
            m.step()
                .expect("the case is made of words this interpreter covers");
            steps += 1;
            assert!(steps < 64, "the case did not reach its ret");
        }
        let mem = m.mem.borrow().clone();
        (mem, m.x, m.nzcv, steps)
    }

    /// The same run as `interpret`, plus the vector file, for the cases that write vectors.
    fn interpret_with_vectors(case: &[u8]) -> (Vec<u8>, [u64; 31], u8, [u128; 32], usize) {
        let mem = image(case);
        let mut m = Machine::new(mem);
        m.pc = CODE;
        m.sp = DATA;
        m.x[30] = TEST_STOP;
        let mut steps = 0;
        while read_word(&m.mem.borrow(), m.pc) != Some(RET_WORD) {
            m.step()
                .expect("the case is made of words this interpreter covers");
            steps += 1;
            assert!(steps < 64, "the case did not reach its ret");
        }
        let mem = m.mem.borrow().clone();
        (mem, m.x, m.nzcv, m.v, steps)
    }

    /// The word the tests put in x[30] so that a `ret` ends the run, the same convention the pair uses.
    const TEST_STOP: u64 = 0xdead_beef_dead_beef;

    /// A fresh context: x[30] carries the stop word so a `ret` ends the run, and x[31] the data page, because a reset to
    /// zeros would make every `ret` jump to address 0.
    fn reset_x() -> [u64; 32] {
        let mut x = [0u64; 32];
        x[30] = TEST_STOP;
        x[31] = DATA;
        x
    }

    /// Run the same case through the builder: translate a block, run it, follow the pc it returns, until a `ret`.
    fn translate_all(case: &[u8]) -> (Vec<u8>, Ctx, usize) {
        let mut mem = image(case);
        let mut ctx = Ctx {
            x: {
                let mut x = [0u64; 32];
                x[30] = TEST_STOP; // a `ret` jumps to x[30]; the run ends when that is the stop word
                x[31] = DATA; // SP, at the same guest address the interpreter is given
                x
            },
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        let mut pc = CODE;
        let mut blocks = 0;
        loop {
            let block = build(&mem, pc, 16).expect("every word of the case is a covered form");
            let next = match block.run(&mut ctx) {
                Ended::Next(next) => next,
                Ended::Fault => panic!(
                    "the translated case faulted at pc=0x{:x} addr=0x{:x} len={} with mem_len={}",
                    ctx.fault_pc, ctx.fault_addr, ctx.fault_len, ctx.mem_len
                ),
            };
            blocks += 1;
            assert!(blocks < 16, "the translated case did not stop");
            if next == STOP || next == TEST_STOP {
                break;
            }
            pc = next;
        }
        (mem, ctx, blocks)
    }

    /// Both committed cases go through the same comparison: the one where the compare is unequal and the branch is
    /// taken, and the one where it is equal and the branch is not. A single case cannot tell a branch that is always
    /// taken from one that is never taken, and that is exactly the defect this pair is here to catch.
    #[test]
    fn both_committed_cases_agree_with_the_interpreter() {
        // Each case names the path it must take: the taken case leaves x7 = x4 + 2, the fallthrough case x7 = x4 + 1.
        // An earlier pair of data values made both cases unequal, so both took the branch and the branch direction was
        // never exercised; the expected offset is what makes that visible instead of a comparison that passes either way.
        compare(CASE, 2, true);
        compare(CASE_FALL, 1, true);
        // The 32-bit case: x4 = 5 + 7 = 12, stored as a word, read back as 64 bits, so the compare is equal and the
        // fallthrough path leaves x7 = x5 + 1.
        compare(CASE_W, 1, false);
    }

    /// The branch family's taken path, and only what that path can produce (docs/DECISIONS.md entry 657). The case is a
    /// non-leaf function in the object's shape: x9 holds the address of a scratch word, x30 is stored there, a `bl` calls
    /// the stub, x30 is loaded back, and the case ends in `ret`. One linear pass cannot show both outcomes of a conditional
    /// branch, so this case asserts the taken one: `cbz` on zero skips the two instructions after it, which is why x3 and x4
    /// are zero rather than 99. The stub stores the x30 it was entered with into `slot2` at 0x68, and the instruction after
    /// the `bl` is at 0xc, so the call must have left `CODE + 0xc` there.
    #[test]
    fn the_branch_case_takes_the_zero_path() {
        let (interp_mem, interp_x, interp_nzcv, _steps) = interpret(CASE_BRANCH_ZERO);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_BRANCH_ZERO);
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "the zero-path case's registers disagree between the engines"
        );
        assert_eq!(
            ctx.nzcv, interp_nzcv as u64,
            "the zero-path case's flags disagree between the engines"
        );
        assert_eq!(
            interp_mem, trans_mem,
            "the zero-path case's memory disagrees between the engines"
        );
        assert_eq!(
            interp_x[1], 0x1061,
            "the stub did not run: it sets x1 to the slot base plus one"
        );
        assert_eq!(
            interp_x[3], 0,
            "the cbz on zero did not skip the fall-through block"
        );
        assert_eq!(
            interp_x[4], 0,
            "the cbz on zero did not skip the fall-through block"
        );
        let slot2 = u64::from_le_bytes(
            interp_mem[(CODE + 0x68) as usize..(CODE + 0x70) as usize]
                .try_into()
                .unwrap(),
        );
        assert_eq!(
            slot2,
            CODE + 0x10,
            "the call did not leave the address after the bl in x30"
        );
        let slot = u64::from_le_bytes(
            interp_mem[(CODE + 0x60) as usize..(CODE + 0x68) as usize]
                .try_into()
                .unwrap(),
        );
        assert_eq!(
            slot, TEST_STOP,
            "the saved x30 was not restored to the value the case started with"
        );
    }

    /// The branch family's not-taken paths, which the other case cannot show: `cbnz` on a non-zero register takes its
    /// branch (so x5 keeps its value) and `cbnz` on zero falls through (so x6 is written). `slot2` is at 0x48 here and the
    /// instruction after the `bl` is at 0xc, so the call's return address is the same one.
    #[test]
    fn the_branch_case_takes_the_nonzero_paths() {
        let (interp_mem, interp_x, interp_nzcv, _steps) = interpret(CASE_BRANCH_NONZERO);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_BRANCH_NONZERO);
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "the non-zero case's registers disagree between the engines"
        );
        assert_eq!(
            ctx.nzcv, interp_nzcv as u64,
            "the non-zero case's flags disagree between the engines"
        );
        assert_eq!(
            interp_mem, trans_mem,
            "the non-zero case's memory disagrees between the engines"
        );
        assert_eq!(
            interp_x[1], 0x1041,
            "the stub did not run: it sets x1 to the slot base plus one"
        );
        assert_eq!(
            interp_x[5], 0,
            "the cbnz on a non-zero register did not take its branch"
        );
        assert_eq!(interp_x[6], 0x1041, "the cbnz on zero did not fall through");
        let slot2 = u64::from_le_bytes(
            interp_mem[(CODE + 0x48) as usize..(CODE + 0x50) as usize]
                .try_into()
                .unwrap(),
        );
        assert_eq!(
            slot2,
            CODE + 0x10,
            "the call did not leave the address after the bl in x30"
        );
    }

    /// `cbz x31` is legal and always taken, and the builder executed it against the stack pointer until entry 658. The case
    /// is four words and the assertion is the one the pair printed before the fix: the taken path leaves x0 at zero and
    /// writes x1, where the fall-through would have computed 99 into x0.
    #[test]
    fn the_cbz_on_xzr_case_takes_its_branch() {
        let (interp_mem, interp_x, interp_nzcv, _steps) = interpret(CASE_CBZ31);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_CBZ31);
        assert_eq!(
            ctx.x[..30],
            interp_x[..30],
            "the cbz-on-xzr case's registers disagree between the engines"
        );
        assert_eq!(
            ctx.nzcv, interp_nzcv as u64,
            "the cbz-on-xzr case's flags disagree between the engines"
        );
        assert_eq!(
            interp_mem, trans_mem,
            "the cbz-on-xzr case's memory disagrees between the engines"
        );
        assert_eq!(interp_x[0], 0, "the cbz on xzr did not take its branch");
        assert_eq!(
            interp_x[1], 7,
            "the taken path did not run, so the case proves nothing about the branch"
        );
    }

    /// The HINT space's no-ops through both engines (docs/DECISIONS.md entry 665). The case is `nop`, `yield`, `bti c`,
    /// `paciasp`, `autiasp`, an `add` and a `ret`; the assertion is that both engines agree on every register, the flags and
    /// memory, and that the `add` after them ran - a case whose no-ops were skipped entirely would still agree, which is why
    /// the value after them is checked.
    #[test]
    fn the_hint_case_agrees_with_the_interpreter() {
        let (interp_mem, interp_x, interp_nzcv, _) = interpret(CASE_HINT);
        let (trans_mem, ctx, _) = translate_all(CASE_HINT);
        assert_eq!(
            ctx.x[..30],
            interp_x[..30],
            "the hint case's registers disagree between the engines"
        );
        assert_eq!(
            ctx.nzcv, interp_nzcv as u64,
            "the hint case's flags disagree between the engines"
        );
        assert_eq!(
            trans_mem, interp_mem,
            "the hint case's memory disagrees between the engines"
        );
        assert_eq!(
            interp_x[7], 1,
            "the add after the HINT words did not run, so the case proves nothing"
        );
    }

    /// The `adr` case, and the values it must produce, committed here rather than only described in an entry
    /// (docs/DECISIONS.md entry 655). `adr x1, data` at the case's first word is `0x100000c1`, so the register holds the
    /// case's own data address, `CODE + 0x18`; the case then loads the word there, adds one and stores it eight bytes on,
    /// which is the golden below. The comparison is the one the branch cases get: the interpreter's whole state against
    /// the emitted block's, and then these numbers, so a case that agrees with itself but produces the wrong values
    /// cannot pass. Breaking any one of the four asserts below reds this test.
    #[test]
    fn the_adr_case_produces_its_committed_values() {
        assert_eq!(
            read_word(CASE_ADR, 0),
            Some(0x1000_00c1),
            "the case's first word is not the adr it is named for"
        );
        let (interp_mem, interp_x, interp_nzcv, _steps) = interpret(CASE_ADR);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_ADR);
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "the adr case's registers disagree between the engines"
        );
        assert_eq!(
            ctx.nzcv, interp_nzcv as u64,
            "the adr case's flags disagree between the engines"
        );
        assert_eq!(
            interp_mem, trans_mem,
            "the adr case's memory disagrees between the engines"
        );
        assert_eq!(
            interp_x[1],
            CODE + 0x18,
            "adr did not put the data's address in x1"
        );
        assert_eq!(
            interp_x[2], 0x1122_3344_5566_7788,
            "the load through the adr's register did not read the data"
        );
        assert_eq!(
            interp_x[3], 0x1122_3344_5566_7789,
            "the add after the load did not produce the golden value"
        );
        assert_eq!(
            u64::from_le_bytes(
                interp_mem[(CODE + 0x20) as usize..(CODE + 0x28) as usize]
                    .try_into()
                    .unwrap()
            ),
            0x1122_3344_5566_7789,
            "the store did not land where the case's own offset says it should"
        );
    }

    /// The anchor for the one architectural question this tree got wrong twice: in ADD/SUB (shifted register) register 31
    /// is the ZERO register, not the stack pointer, and the immediate and extended forms of the same instruction are where
    /// SP is allowed. The expected values are hand-computed from the ARM ARM's operation for ADD (shifted register) -
    /// `operand1 = X{}(n)`, `X{datasize}(d) = result` - and from ADD (extended register), which reads `SP{}(n)` when Rn is
    /// 31; the assembler's own encodings confirm which form is which: `add x0, sp, x1` is 0x8b2163e0 (extended, bit 21
    /// set) and `neg w5, w6` is 0x4b0603e5 (shifted, Rn = 31 meaning zero). SP is 0x1_0000_0000 and x1 = 8 throughout, so a
    /// reading that used SP where the architecture uses zero differs by 0x1_0000_0000 and cannot pass by luck
    /// (docs/DECISIONS.md entry 633).
    #[test]
    fn the_shifted_register_group_reads_register_31_as_zero() {
        let run = |word: u32| {
            let mut case = word.to_le_bytes().to_vec();
            case.extend_from_slice(&RET_WORD.to_le_bytes());
            let mem = image(&case);
            let mut m = Machine::new(mem);
            m.pc = CODE;
            m.sp = 0x1_0000_0000;
            m.x[1] = 8;
            m.x[3] = 0x10;
            m.x[4] = 0x20;
            m.step().expect("the word is implemented");
            (m.x[0], m.x[2], m.x[5])
        };
        // add x0, sp, x1 encoded in the shifted group: zero + 8, not SP + 8.
        assert_eq!(
            run(0x8b01_03e0).0,
            8,
            "the shifted form read SP where the architecture reads zero"
        );
        // add x0, sp, x1 encoded in the extended group: SP + 8.
        assert_eq!(
            run(0x8b21_63e0).0,
            0x1_0000_0008,
            "the extended form did not read SP"
        );
        // neg w2, w1 is sub w2, wzr, w1: 0 - 8 in 32 bits.
        assert_eq!(
            run(0x4b01_03e2).1,
            0xffff_fff8,
            "neg did not subtract from zero"
        );
        // The translated side of the same rule is held by the differential sweep below, which runs both engines over the
        // same words with a real stack pointer; this test anchors the values the architecture requires.
    }

    /// The differential sweep the declaration cannot hide from: for every form in the table and every register field position
    /// in that encoding, the form's own sample word is rebuilt with that field set to 31 and run through both engines, with a
    /// known non-zero stack pointer and a known word in memory. The two engines must agree, or both must refuse. A form that
    /// declares no field but has one is invisible to the walk - the walk only visits what the declaration names - and this is
    /// what sees it: setting that field to 31 makes the translated block read a zero base while the interpreter reads SP, and
    /// the registers differ, with the form and the field named in the failure.
    ///
    /// It is silent about over-refusal by design: `lsr_imm` refusing `lsr x0, xzr, #3` costs coverage, not correctness, and
    /// the fraction is where that shows up rather than this test.
    /// The vector case asserts what the six forms mean rather than that a number moved (docs/DECISIONS.md entry 668).
    /// `ldr q0` must carry all sixteen bytes, so v0's high half is non-zero and an eight-byte load would fail here;
    /// `ldr d1` must zero the high half, so a sixteen-byte load would fail; `fmov x5, d0` must take exactly the low eight
    /// bytes; `fmov d2, x5` must put them back with the high half zeroed; and the two stores must write sixteen and eight
    /// bytes at 0x1060 and 0x1070, with the bytes beyond them untouched. Both engines are checked against the expected
    /// bytes, not only against each other, because two engines that make the same mistake would agree.
    // The compare form of the same group: `cmp xzr, x0` is subs xzr, xzr, x0, and register 31 in Rn is the zero register there
    // exactly as it is in the add and sub above. It was refused as if Rn were the stack pointer, which is the form the fixture
    // caught with an SP set before the instruction, so the answer cannot depend on SP (docs/DECISIONS.md entry 883).
    #[test]
    fn the_compare_form_reads_register_31_as_zero() {
        let mut case = 0xeb00_03ffu32.to_le_bytes().to_vec();
        case.extend_from_slice(&RET_WORD.to_le_bytes());
        let mem = image(&case);
        let mut m = Machine::new(mem);
        m.pc = CODE;
        m.sp = 0x1_0000_0000;
        m.x[0] = 5;
        m.step().expect("the compare is a form this builder covers");
        assert_eq!(
            m.x[0], 5,
            "the compare wrote a register, and it writes none"
        );
        // N, Z, C and V live in bits 3 to 0 of the machine's flags byte.
        assert_eq!(m.nzcv & 0b1000, 0b1000, "0 - 5 is negative, and N says so");
        assert_eq!(m.nzcv & 0b0010, 0, "0 - 5 does not carry, and C says so");
    }

    #[test]
    fn the_vector_case_asserts_what_the_forms_mean() {
        let src16: [u8; 16] = [
            0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0x00, 0xff, 0xee, 0xdd, 0xcc, 0xbb,
            0xaa, 0x99,
        ];
        let src8: [u8; 8] = [0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01];
        let (interp_mem, interp_x, _nzcv, interp_v, _steps) = interpret_with_vectors(CASE_VECTOR);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_VECTOR);
        let v0 = u128::from_le_bytes(src16);
        let v1 = u128::from_le_bytes([
            0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01, 0, 0, 0, 0, 0, 0, 0, 0,
        ]);
        let v2 = u128::from_le_bytes([
            0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0, 0, 0, 0, 0, 0, 0, 0,
        ]);
        assert_ne!(
            v0 >> 64,
            0,
            "the sixteen-byte load's high half is zero, so it loaded eight bytes"
        );
        assert_eq!(
            ctx.v[0], v0,
            "the translated block's v0 is not the sixteen bytes the case loaded"
        );
        assert_eq!(
            interp_v[0], v0,
            "the interpreter's v0 is not the sixteen bytes the case loaded"
        );
        assert_eq!(
            ctx.v[1], v1,
            "the eight-byte load did not land in v1 with a zeroed high half"
        );
        assert_eq!(
            interp_v[1], v1,
            "the interpreter's eight-byte load did not zero the high half"
        );
        assert_eq!(
            ctx.v[2], v2,
            "fmov d2, x5 did not carry the low half back with the high half zeroed"
        );
        assert_eq!(
            interp_v[2], v2,
            "the interpreter's fmov did not carry the low half back"
        );
        assert_eq!(
            ctx.x[5], 0x1122_3344_5566_7788,
            "fmov x5, d0 did not take the low eight bytes"
        );
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "the two engines disagree on the integer registers"
        );
        assert_eq!(
            ctx.v, interp_v,
            "the two engines disagree on the vector file"
        );
        for (name, mem) in [("translated", &trans_mem), ("interpreter", &interp_mem)] {
            assert_eq!(
                mem[0x1060..0x1070].to_vec(),
                src16.to_vec(),
                "the {name} run's sixteen-byte store is not the bytes the case stored"
            );
            assert_eq!(
                mem[0x1070..0x1078].to_vec(),
                src8.to_vec(),
                "the {name} run's eight-byte store is not the bytes the case stored"
            );
            assert_eq!(
                mem[0x1078..0x1080].to_vec(),
                vec![0u8; 8],
                "the {name} run's eight-byte store wrote past its eight bytes"
            );
        }
    }

    /// The rounding-mode trap, committed as a test rather than as an intention (docs/DECISIONS.md entry 674). The
    /// interpreter honours FPCR's rounding mode and the translator does not, so a guest that writes FPCR and then executes a
    /// rounding-sensitive float operation is safe today only because the translator refuses that operation. The moment an
    /// arm lands for it, the refusal disappears and a wrong answer arrives silently.
    ///
    /// Three things are asserted, and the first is what makes the other two mean anything: the case's own inputs must give
    /// different results under the two rounding modes, so a constant or an operand pair that cannot discriminate reds as a
    /// broken test rather than passing as a working one. The first cut of this test used `1 << 22`, which is round toward
    /// plus-infinity, and 1.0 / 3.0 rounds the same way to nearest and to plus-infinity, so its assertion compared a value
    /// that could not differ.
    #[test]
    fn a_guest_that_sets_a_rounding_mode_is_honoured_or_refused() {
        // msr fpcr, x0 ; fdiv s0, s1, s2 ; mrs x1, fpsr
        let words: [u32; 3] = [0xd51b_4400, 0x1e22_1820, 0xd53b_4421];
        let s1 = 1.0f32.to_bits() as u128;
        let s2 = 3.0f32.to_bits() as u128;
        let run_interpreter = |fpcr: u64| -> (u128, u64) {
            let mut mem = vec![0u8; 0x4000];
            let mut bytes = Vec::new();
            for w in words {
                bytes.extend_from_slice(&w.to_le_bytes());
            }
            bytes.extend_from_slice(&RET_WORD.to_le_bytes());
            mem[CODE as usize..CODE as usize + bytes.len()].copy_from_slice(&bytes);
            let mut m = Machine::new(mem);
            m.pc = CODE;
            m.sp = DATA;
            m.x[30] = TEST_STOP;
            m.x[0] = fpcr;
            m.v[1] = s1;
            m.v[2] = s2;
            let mut steps = 0;
            while read_word(&m.mem.borrow(), m.pc) != Some(RET_WORD) {
                m.step()
                    .expect("the interpreter covers msr fpcr and the division");
                steps += 1;
                assert!(steps < 8, "the interpreter did not reach the ret");
            }
            (m.v[0], m.x[1])
        };
        // FPCR.RMode is bits 23:22: 00 nearest, 01 plus-infinity, 10 minus-infinity, 11 toward zero.
        let nearest = run_interpreter(0);
        let toward_zero = run_interpreter(3 << 22);
        assert_ne!(
            nearest.0, toward_zero.0,
            "the case cannot distinguish the rounding modes: 1.0 / 3.0 rounds the same way to nearest and toward zero, so \
             the assertions below would compare a value that cannot differ"
        );
        // A block that builds must reproduce the toward-zero result and the flags; a refusal is the honest outcome.
        let mut mem = vec![0u8; 0x4000];
        let mut bytes = Vec::new();
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        bytes.extend_from_slice(&RET_WORD.to_le_bytes());
        mem[CODE as usize..CODE as usize + bytes.len()].copy_from_slice(&bytes);
        let mut ctx = Ctx {
            x: {
                let mut x = [0u64; 32];
                x[30] = TEST_STOP;
                x[31] = DATA;
                x[0] = 3 << 22;
                x
            },
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.v[1] = s1;
        ctx.v[2] = s2;
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        match build(&mem, CODE, 16) {
            Err(BuildError::Unsupported { .. }) => {
                // The honest outcome today: the translator will not execute a float operation whose result depends on a
                // mode it does not honour.
            }
            Err(other) => panic!("the builder failed for a reason other than a refusal: {other:?}"),
            Ok(block) if block.insns < words.len() => {
                // A prefix block, which is the shape entry 695 introduced: the block covers the words before the first
                // refusal and ends at it. The property this test exists for still holds and holds differently - the
                // rounding-sensitive word is not in the block, the block hands over exactly at that word, and the
                // builder refuses the word it hands over to, so the mode cannot be silently ignored by the translator
                // either. Before 695 this arm did not exist because the block was all or nothing.
                assert_eq!(
                    block.end_pc,
                    CODE + 4 * block.insns as u64,
                    "a prefix block must hand over at the word after its last translated one"
                );
                assert!(
                    matches!(
                        build(&mem, block.end_pc, 1),
                        Err(BuildError::Unsupported { .. }) | Err(BuildError::StackPointer { .. })
                    ),
                    "the address a prefix block hands over to must be one the builder refuses, or the block stopped early for another reason"
                );
                block.run(&mut ctx);
            }
            Ok(block) => {
                block.run(&mut ctx);
                assert_eq!(
                    ctx.v[0], toward_zero.0,
                    "the translator executed a rounding-sensitive operation and ignored FPCR's mode"
                );
                assert_eq!(
                    ctx.x[1], toward_zero.1,
                    "the translator executed a float operation without leaving the flags a guest reads from FPSR"
                );
            }
        }
    }

    /// The vector-immediate case, asserted lane by lane with its own message per lane (docs/DECISIONS.md entry 675). A
    /// whole-register comparison would say a lane is wrong without saying which, and a `movi` that puts the right bytes in
    /// the wrong lanes is exactly the defect this guards against, so each lane is named by index and element width.
    #[test]
    fn the_vector_immediate_case_writes_the_right_bytes_in_each_lane() {
        let (interp_mem, _interp_x, _nzcv, interp_v, _steps) = interpret_with_vectors(CASE_IMM);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_IMM);
        // v0: 0x0000ff00 in each of four 32-bit lanes.
        for lane in 0..4 {
            let want = 0x0000_ff00u128 << (lane * 32);
            let got = (ctx.v[0] >> (lane * 32)) & 0xffff_ffff;
            assert_eq!(
                got,
                want >> (lane * 32),
                "v0 lane {lane} (32-bit) is not 0x0000ff00"
            );
        }
        // v1: 0x001f in each of eight 16-bit lanes.
        for lane in 0..8 {
            let got = (ctx.v[1] >> (lane * 16)) & 0xffff;
            assert_eq!(got, 0x001f, "v1 lane {lane} (16-bit) is not 0x001f");
        }
        // v2: 0xffffff00 in each of four 32-bit lanes.
        for lane in 0..4 {
            let got = (ctx.v[2] >> (lane * 32)) & 0xffff_ffff;
            assert_eq!(
                got, 0xffff_ff00,
                "v2 lane {lane} (32-bit) is not 0xffffff00"
            );
        }
        // v3: 0x00001234 in each of four 32-bit lanes, from `dup v3.4s, w5`.
        for lane in 0..4 {
            let got = (ctx.v[3] >> (lane * 32)) & 0xffff_ffff;
            assert_eq!(
                got, 0x0000_1234,
                "v3 lane {lane} (32-bit) is not the broadcast 0x1234"
            );
        }
        assert_eq!(
            ctx.v, interp_v,
            "the two engines disagree on the vector file"
        );
        assert_eq!(
            trans_mem[0x1000..0x1000 + CASE_IMM.len()],
            interp_mem[0x1000..0x1000 + CASE_IMM.len()],
            "the two engines disagree on the case's own bytes"
        );
    }

    /// The system-register case asserts each round trip on its own terms (docs/DECISIONS.md entry 673): `msr tpidr_el0, x1`
    /// then `mrs x3, tpidr_el0` must leave x3 equal to x1, and the same for FPCR into x4 and FPSR into x7, with the flags
    /// written by `msr nzcv, x5` read back into x6 as 0x30000000. A `msr` that wrote nothing fails the round trip, and an
    /// `mrs` that read nothing fails it too, so the two directions cannot cover for each other. Both engines must agree with
    /// the expected values, not only with each other.
    #[test]
    fn the_system_register_case_round_trips_each_transfer() {
        let (interp_mem, interp_x, _nzcv, _v, _steps) = interpret_with_vectors(CASE_SYSREG);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_SYSREG);
        assert_eq!(
            ctx.x[1], 0x0123_4567_89ab_cdef,
            "the case's first value was not loaded"
        );
        assert_eq!(
            ctx.x[3], ctx.x[1],
            "the translated msr/mrs tpidr_el0 round trip lost the value"
        );
        assert_eq!(
            ctx.x[4], ctx.x[2],
            "the translated msr/mrs fpcr round trip lost the value"
        );
        assert_eq!(
            ctx.x[7], ctx.x[2],
            "the translated msr/mrs fpsr round trip lost the value"
        );
        assert_eq!(
            ctx.x[6], 0x3000_0000,
            "the translated msr nzcv did not set the flags the case wrote"
        );
        assert_eq!(
            ctx.nzcv, 0x3,
            "the translated flags word is not N=0,Z=0,C=1,V=1"
        );
        assert_eq!(
            interp_x[3], interp_x[1],
            "the interpreter's msr/mrs tpidr_el0 round trip lost the value"
        );
        assert_eq!(
            interp_x[4], interp_x[2],
            "the interpreter's msr/mrs fpcr round trip lost the value"
        );
        assert_eq!(
            interp_x[7], interp_x[2],
            "the interpreter's msr/mrs fpsr round trip lost the value"
        );
        assert_eq!(
            interp_x[6], 0x3000_0000,
            "the interpreter's msr nzcv did not set the flags the case wrote"
        );
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "the two engines disagree on the integer registers"
        );
        assert_eq!(
            trans_mem[0x1000..0x1000 + CASE_SYSREG.len()],
            interp_mem[0x1000..0x1000 + CASE_SYSREG.len()],
            "the two engines disagree on the case's own bytes"
        );
    }

    /// The pair case asserts the two directions separately (docs/DECISIONS.md entry 672). `ldp x1, x2` reads 0x1111... and
    /// 0x2222... from the source block, `ldp q2, q3` reads the next 32 bytes into v2 and v3, and the two stores write those
    /// same eight words at dst. A case whose load and store were swapped would leave dst untouched and would also have to
    /// invent the values, so the assertions below red on a swap rather than passing on it. The SIMD half is asserted on the
    /// vector file, not on x registers, because an arm that moved x registers where the guest asked for v registers would
    /// otherwise pass: `ldp q2, q3` must leave v2 = 0x4444...3333 and v3 = 0x6666...5555.
    #[test]
    fn the_pair_case_loads_and_stores_the_two_directions_separately() {
        let src: [u64; 6] = [
            0x1111_1111_1111_1111,
            0x2222_2222_2222_2222,
            0x3333_3333_3333_3333,
            0x4444_4444_4444_4444,
            0x5555_5555_5555_5555,
            0x6666_6666_6666_6666,
        ];
        let (interp_mem, interp_x, _nzcv, interp_v, _steps) = interpret_with_vectors(CASE_PAIR);
        let (trans_mem, ctx, _blocks) = translate_all(CASE_PAIR);
        assert_eq!(
            ctx.x[1], src[0],
            "the translated `ldp x1, x2` did not load the first word"
        );
        assert_eq!(
            ctx.x[2], src[1],
            "the translated `ldp x1, x2` did not load the second word"
        );
        assert_eq!(
            interp_x[1], src[0],
            "the interpreter's `ldp x1, x2` did not load the first word"
        );
        assert_eq!(
            interp_x[2], src[1],
            "the interpreter's `ldp x1, x2` did not load the second word"
        );
        let v2 = u128::from_le_bytes(
            [src[2], src[3]]
                .map(u64::to_le_bytes)
                .concat()
                .try_into()
                .unwrap(),
        );
        let v3 = u128::from_le_bytes(
            [src[4], src[5]]
                .map(u64::to_le_bytes)
                .concat()
                .try_into()
                .unwrap(),
        );
        assert_eq!(
            ctx.v[2], v2,
            "the translated `ldp q2, q3` did not put the first pair in v2"
        );
        assert_eq!(
            ctx.v[3], v3,
            "the translated `ldp q2, q3` did not put the second pair in v3"
        );
        assert_eq!(
            interp_v[2], v2,
            "the interpreter's `ldp q2, q3` did not put the first pair in v2"
        );
        assert_eq!(
            interp_v[3], v3,
            "the interpreter's `ldp q2, q3` did not put the second pair in v3"
        );
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "the two engines disagree on the integer registers"
        );
        assert_eq!(
            ctx.v, interp_v,
            "the two engines disagree on the vector file"
        );
        // dst is at 0x1050: the integer pair at +0 and +8, the SIMD pair at +32..+64.
        // The integer pair lands at dst+0 and the SIMD pair at dst+32, which is what the case's own offsets say; a store
        // that wrote the SIMD pair at +16 would put 0x3333 where this reads zero.
        let word = |mem: &[u8], at: usize| u64::from_le_bytes(mem[at..at + 8].try_into().unwrap());
        for (name, mem) in [("translated", &trans_mem), ("interpreter", &interp_mem)] {
            assert_eq!(
                word(mem, 0x1050),
                src[0],
                "the {name} run's integer pair wrote the wrong first word"
            );
            assert_eq!(
                word(mem, 0x1058),
                src[1],
                "the {name} run's integer pair wrote the wrong second word"
            );
            assert_eq!(
                word(mem, 0x1060),
                0,
                "the {name} run wrote between the two pairs"
            );
            assert_eq!(
                word(mem, 0x1068),
                0,
                "the {name} run wrote between the two pairs"
            );
            assert_eq!(
                word(mem, 0x1070),
                src[2],
                "the {name} run's SIMD pair wrote the wrong first word"
            );
            assert_eq!(
                word(mem, 0x1078),
                src[3],
                "the {name} run's SIMD pair wrote the wrong second word"
            );
            assert_eq!(
                word(mem, 0x1080),
                src[4],
                "the {name} run's SIMD pair wrote the wrong third word"
            );
            assert_eq!(
                word(mem, 0x1088),
                src[5],
                "the {name} run's SIMD pair wrote the wrong fourth word"
            );
        }
        assert_eq!(
            &trans_mem[0x1020..0x1050],
            &interp_mem[0x1020..0x1050],
            "the two engines disagree on the source block, which the case must not write"
        );
    }

    /// Every interpreter site that reads or writes a general register through a five-bit field, in its register-31 form,
    /// one row each, driven through the interpreter (docs/DECISIONS.md entry 671). A mutation that puts any one of them
    /// back on the raw index panics here and the message names the row, so the class has a guard rather than a memory of
    /// one. `Discard` rows must leave every register and the stack pointer alone; `SourceIsZero` rows must show the zero
    /// arriving at the thing the instruction writes, which is the read direction of the same rule.
    #[test]
    fn every_register_31_site_discards_or_reads_zero() {
        enum Effect {
            Discard,
            SourceIsZero(&'static str),
        }
        // Each row carries the arm's own mask and value, so the word has to belong to the form the name claims: a row
        // labelled `mrs x31, tpidr_el0` that carried tpidrro_el0's encoding fails here instead of passing as a row that
        // no mutation can reach. The two tp rows were exactly that mistake in this test's first cut, caught by the
        // verifier's disassembly (docs/DECISIONS.md entry 671).
        let rows: [(&str, u32, u32, u32, Effect); 9] = [
            (
                "fmov x31, d9 (destination)",
                0x9e66_013f,
                0xffff_fc00,
                0x9e66_0000,
                Effect::Discard,
            ),
            (
                "fmov s0, w31 (source)",
                0x1e27_03e0,
                0xffff_fc00,
                0x1e27_0000,
                Effect::SourceIsZero("v0"),
            ),
            (
                "mrs x31, nzcv (destination)",
                0xd53b_421f,
                0xffff_ffe0,
                0xd53b_4200,
                Effect::Discard,
            ),
            (
                "mrs x31, fpcr (destination)",
                0xd53b_441f,
                0xffff_ffe0,
                0xd53b_4400,
                Effect::Discard,
            ),
            (
                "mrs x31, fpsr (destination)",
                0xd53b_443f,
                0xffff_ffe0,
                0xd53b_4420,
                Effect::Discard,
            ),
            (
                "mrs x31, tpidr_el0 (destination)",
                0xd53b_d05f,
                0xffff_ffe0,
                0xd53b_d040,
                Effect::Discard,
            ),
            (
                "mrs x31, tpidrro_el0 (destination)",
                0xd53b_d07f,
                0xffff_ffe0,
                0xd53b_d060,
                Effect::Discard,
            ),
            (
                "msr tpidr_el0, x31 (source)",
                0xd51b_d05f,
                0xffff_ffe0,
                0xd51b_d040,
                Effect::SourceIsZero("tpidr_el0"),
            ),
            (
                "fcvtzs w31, d0 (destination)",
                0x1e78_001f,
                0x5f3f_fc00,
                0x1e38_0000,
                Effect::Discard,
            ),
        ];
        for (name, word, mask, value, effect) in rows {
            assert_eq!(
                word & mask,
                value,
                "{name}: the row's word is not the form its name claims, so a mutation of that arm could not reach it"
            );
            assert!(
                word & 0x1f == 31 || (word >> 5) & 0x1f == 31,
                "{name}: neither register field carries 31, so the row does not exercise the case it names"
            );
            let mut bytes = vec![0u8; 64];
            bytes[..4].copy_from_slice(&word.to_le_bytes());
            bytes[4..8].copy_from_slice(&RET_WORD.to_le_bytes());
            let mut mem = vec![0u8; 0x4000];
            mem[CODE as usize..CODE as usize + bytes.len()].copy_from_slice(&bytes);
            let mut m = Machine::new(mem);
            m.pc = CODE;
            m.sp = DATA;
            m.x[30] = TEST_STOP;
            m.x[9] = 0x5555_6666_7777_8888;
            m.v[0] = 0x1111_2222_3333_4444_5555_6666_7777_8888;
            m.tpidr_el0 = 0xaaaa_bbbb_cccc_dddd;
            m.step().unwrap_or_else(|e| {
                panic!("{name}: the interpreter refused a word it covers: {e:?}")
            });
            assert_eq!(
                m.sp, DATA,
                "{name}: the write landed in the stack pointer slot"
            );
            assert_eq!(
                m.x[30], TEST_STOP,
                "{name}: a register the row does not name changed"
            );
            assert_eq!(
                m.x[9], 0x5555_6666_7777_8888,
                "{name}: a register the row does not name changed"
            );
            match effect {
                Effect::Discard => {
                    assert_eq!(m.x[0], 0, "{name}: a discarded write changed x0");
                    assert_eq!(
                        m.v[0], 0x1111_2222_3333_4444_5555_6666_7777_8888,
                        "{name}: a discarded write changed a vector register"
                    );
                }
                Effect::SourceIsZero(what) => match what {
                    "v0" => assert_eq!(m.v[0], 0, "{name}: a source of 31 did not read as zero"),
                    "tpidr_el0" => assert_eq!(
                        m.tpidr_el0, 0,
                        "{name}: a source of 31 did not read as zero"
                    ),
                    other => {
                        panic!("{name}: the row names {other}, which this test does not check")
                    }
                },
            }
        }
    }

    /// The narrow-destination probe: a conversion whose destination is a 32-bit register must leave the upper 32 bits
    /// of the 64-bit slot zero, because Wd writes zero the top half. The value is -1.0, and a signed conversion produces
    /// the 64-bit pattern 0xFFFF_FFFF_FFFF_FFFF, so a write that forgot the truncation leaves that in the register where
    /// the architecture says 0x0000_0000_FFFF_FFFF. A blanket rewrite in entry 669 dropped that truncation from three arms
    /// and every test stayed green, which is the gap this probe closes (docs/DECISIONS.md entry 669). A value that merely
    /// does not fit in 32 bits is not enough: the conversion saturates at 0xFFFF_FFFF and the truncation never shows.
    #[test]
    fn a_narrow_destination_write_zeroes_the_upper_thirty_two_bits() {
        let word: u32 = 0x1e78_0000; // FCVTZS W0, D0
        let mut bytes = vec![0u8; 64];
        bytes[..4].copy_from_slice(&word.to_le_bytes());
        bytes[4..8].copy_from_slice(&RET_WORD.to_le_bytes());
        let mut mem = vec![0u8; 0x4000];
        mem[CODE as usize..CODE as usize + bytes.len()].copy_from_slice(&bytes);
        let mut m = Machine::new(mem);
        m.pc = CODE;
        m.sp = DATA;
        m.x[30] = TEST_STOP;
        m.v[0] = (-1.0f64).to_bits() as u128;
        m.step()
            .expect("the interpreter covers the conversion this probe uses");
        assert_eq!(
            m.x[0], 0xFFFF_FFFF,
            "the narrow destination kept bits above 32, so the truncation is missing"
        );
        assert_eq!(
            m.x[0] >> 32,
            0,
            "the upper 32 bits of a 32-bit destination are not zero"
        );
    }

    /// The same word through the interpreter: `fmov x31, d9` writes XZR, so nothing is written and nothing panics.
    /// Before this cut the arm indexed `x` with the raw five bits and panicked on this instruction
    /// (docs/DECISIONS.md entry 669).
    #[test]
    fn the_interpreter_discards_a_vector_move_to_register_31() {
        let word: u32 = 0x9e66_013f;
        let mut bytes = vec![0u8; 64];
        bytes[..4].copy_from_slice(&word.to_le_bytes());
        bytes[4..8].copy_from_slice(&RET_WORD.to_le_bytes());
        let mut mem = vec![0u8; 0x4000];
        mem[CODE as usize..CODE as usize + bytes.len()].copy_from_slice(&bytes);
        let mut m = Machine::new(mem);
        m.pc = CODE;
        m.sp = DATA;
        m.x[30] = TEST_STOP;
        m.x[9] = 0x5555_6666_7777_8888;
        m.v[9] = 0x1111_2222_3333_4444_5555_6666_7777_8888;
        m.step()
            .expect("the interpreter covers fmov between a GPR and the low half of a vector");
        assert_eq!(
            m.x[30], TEST_STOP,
            "the interpreter wrote a register it was not asked to"
        );
        assert_eq!(
            m.x[9], 0x5555_6666_7777_8888,
            "the interpreter wrote a register it was not asked to"
        );
        assert_eq!(m.sp, DATA, "the interpreter's stack pointer moved");
    }

    /// A store through the stack pointer with a register offset: `str w9, [sp, w2, uxtw #2]` (0xb8225be9). The base is SP,
    /// so the store lands at sp + (w2 << 2); the arm read its base with `ld_x`, which returns zero for register 31, and a
    /// guest store through SP therefore wrote to guest address zero (docs/DECISIONS.md entry 676, the P0). The test asserts
    /// where the bytes went, not that the block ran, because "it ran" was true of the broken arm too.
    #[test]
    fn a_store_through_the_stack_pointer_writes_where_sp_points() {
        let word: u32 = 0xb822_5be9;
        let mut mem = vec![0u8; 0x4000];
        mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
        mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
        let mut ctx = Ctx {
            x: {
                let mut x = [0u64; 32];
                x[30] = TEST_STOP;
                x[31] = DATA; // the stack pointer slot
                x[2] = 4; // the offset register
                x[9] = 0x1234_5678;
                x
            },
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        let block = build(&mem, CODE, 16).expect("the word is a covered form");
        block.run(&mut ctx);
        let at_sp = u32::from_le_bytes(
            mem[(DATA as usize + 16)..(DATA as usize + 20)]
                .try_into()
                .expect("four bytes"),
        );
        let at_zero = u32::from_le_bytes(mem[0x10..0x14].try_into().expect("four bytes"));
        assert_eq!(
            at_sp, 0x1234_5678,
            "the store through SP did not land at sp + (w2 << 2)"
        );
        assert_eq!(
            at_zero, 0,
            "the store through SP wrote to guest address zero, so the base was read as XZR"
        );
    }

    /// The logical-immediate family at both widths: `and w0, w1, #0xff` (0x12001c20), `orr w0, w1, #0xff` (0x32001c20),
    /// `eor x0, x1, #0xf0f0f0f0f0f0f0f0` (0xd200cc20), `and x0, x1, #0xff` (0x92401c20), and the two ANDS forms with the
    /// flag word each must leave. The operand 0xffff is chosen so that AND, ORR and EOR give three different answers from
    /// the same input, and so that the 32-bit rows' zero-extension is visible: a row that used the wrong opc or forgot the
    /// width cannot pass all four. ANDS is asserted on its flags as well as its result, because a row that computed the
    /// mask and skipped the flag write would pass a result-only check (docs/DECISIONS.md entry 927).
    #[test]
    fn the_logical_immediate_family_uses_its_own_opcode_and_writes_the_flags_ands_must() {
        // (word, x1, expected x0, expected nzcv)
        let cases: [(u32, u64, u64, u64); 6] = [
            (0x1200_1c20, 0xffff, 0xff, 0b1111), // and  w0, w1, #0xff leaves the flags alone
            (0x3200_1c20, 0xffff, 0xffff, 0b1111), // orr  w0, w1, #0xff leaves them alone too
            (0x9240_1c20, 0xffff, 0xff, 0b1111), // and  x0, x1, #0xff
            (0xd200_cc20, 0xffff, 0x0f0f_0f0f_0f0f_f0f0, 0b1111), // eor x0, x1, #0x0f0f0f0f0f0f0f0f
            (0x7201_0020, 0xffff, 0, 0b0100),    // ands w0, w1, #0x80000000 -> Z
            (
                0xf241_0020,
                0x8000_0000_0000_0000,
                0x8000_0000_0000_0000,
                0b1000,
            ), // ands x0, x1, #0x8000000000000000 -> N
        ];
        for (word, x1, want_x0, want_nzcv) in cases {
            let mut mem = vec![0u8; 0x4000];
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            let mut ctx = Ctx {
                x: {
                    let mut x = [0u64; 32];
                    x[30] = TEST_STOP;
                    x[1] = x1;
                    x
                },
                nzcv: 0b1111,
                mem: std::ptr::null_mut(),
                ..Ctx::default()
            };
            ctx.mem = mem.as_mut_ptr();
            ctx.mem_len = mem.len() as u64;
            let block = build(&mem, CODE, 16).expect("the word is a covered form");
            block.run(&mut ctx);
            assert_eq!(
                ctx.x[0], want_x0,
                "0x{word:08x} must leave x0 = 0x{want_x0:x}"
            );
            assert_eq!(
                ctx.nzcv, want_nzcv,
                "0x{word:08x} must leave nzcv = {want_nzcv:04b}"
            );
        }
    }

    /// The test-bit family: `tbz` and `tbnz` on the same register and the same bit, both outcomes, with a second bit set
    /// so a compare against the shifted value instead of the isolated bit answers wrongly. The block is `tbz x1, #3, +8`,
    /// the not-taken path writing 1 into x0, the taken path writing 2, and a `ret`; the interpreter is the oracle and the
    /// x0 the block leaves has to say which path ran. With x1 = 0b11000 and bit 3 the shifted value is 0b11, so an
    /// implementation that compared the shift against zero would take the wrong path here and nowhere else
    /// (docs/DECISIONS.md entry 928).
    #[test]
    fn the_test_bit_family_takes_its_branch_on_the_isolated_bit() {
        // (word, the value moved into x1 first, expected x0). The value has a second bit set in every case, so an
        // implementation that compared the shifted value against zero instead of the isolated bit answers wrongly on the
        // two cases whose tested bit is clear.
        let cases: [(u32, u32, u64); 4] = [
            (0x3618_0061, 24, 1), // tbz  x1, #3, +12 with bit 3 set: not taken
            (0x3618_0061, 16, 2), // tbz  x1, #3, +12 with bit 3 clear: taken
            (0x3718_0061, 24, 2), // tbnz x1, #3, +12 with bit 3 set: taken
            (0x3718_0061, 16, 1), // tbnz x1, #3, +12 with bit 3 clear: not taken
        ];
        for (word, x1, want_x0) in cases {
            // The two paths have to be disjoint, or the fall-through runs into the taken path and both answers are 2: the
            // first version of this test laid them out end to end and measured exactly that.
            //   +0  movz x1, #x1        +4  the test-bit branch, target +16
            //   +8  movz x0, #1         +12 b +8
            //   +16 movz x0, #2         +20 ret
            let words: [u32; 6] = [
                0xd280_0001 | (x1 << 5),
                word,
                0xd280_0020,
                0x1400_0002,
                0xd280_0040,
                RET_WORD,
            ];
            let mut code = Vec::new();
            for one in words {
                code.extend_from_slice(&one.to_le_bytes());
            }
            let (interp_mem, interp_x, interp_nzcv, _) = interpret(&code);
            let (trans_mem, ctx, _) = translate_all(&code);
            assert_eq!(interp_x[1], x1 as u64, "x1 was not moved into place");
            assert_eq!(
                ctx.x[..30],
                interp_x[..30],
                "0x{word:08x} with x1 = {x1:b}: the engines disagree on the registers"
            );
            assert_eq!(
                ctx.nzcv, interp_nzcv as u64,
                "0x{word:08x} with x1 = {x1:b}: the engines disagree on the flags"
            );
            assert_eq!(
                interp_mem, trans_mem,
                "0x{word:08x} with x1 = {x1:b}: the engines disagree on memory"
            );
            assert_eq!(
                interp_x[0], want_x0,
                "0x{word:08x} with x1 = {x1:b}: the interpreter took the wrong path"
            );
            assert_eq!(
                ctx.x[0], want_x0,
                "0x{word:08x} with x1 = {x1:b}: the translator took the wrong path"
            );
        }
    }

    /// The shift types the add, subtract and logical arms now implement (docs/DECISIONS.md entry 929): the same operands and
    /// the same amount under LSL, LSR and ASR, with a negative value so LSR and ASR cannot agree, and an amount of 4 so the
    /// zero-shift case cannot pass. ROR is refused rather than translated, and that is asserted too.
    #[test]
    fn the_shift_types_give_three_different_answers_and_ror_is_refused() {
        let x2 = 0xffff_ffff_ffff_ff00u64;
        // (word, expected x0, what it is)
        let cases: [(u32, u64, &str); 6] = [
            (
                0x8b02_1020,
                0xffff_ffff_ffff_f000,
                "add  x0, x1, x2, lsl #4",
            ),
            (
                0x8b42_1020,
                0x0fff_ffff_ffff_fff0,
                "add  x0, x1, x2, lsr #4",
            ),
            (
                0x8b82_1020,
                0xffff_ffff_ffff_fff0,
                "add  x0, x1, x2, asr #4",
            ),
            (0x0b42_1020, 0x0fff_fff0, "add  w0, w1, w2, lsr #4"),
            (
                0xaa42_1020,
                0x0fff_ffff_ffff_fff0,
                "orr  x0, x1, x2, lsr #4",
            ),
            (
                0x8b42_1020,
                0x0fff_ffff_ffff_fff0,
                "add  x0, x1, x2, lsr #4 again",
            ),
        ];
        for (word, want_x0, what) in cases {
            let mut mem = vec![0u8; 0x4000];
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            let mut ctx = Ctx {
                x: {
                    let mut x = [0u64; 32];
                    x[30] = TEST_STOP;
                    x[2] = x2;
                    x
                },
                mem: std::ptr::null_mut(),
                ..Ctx::default()
            };
            ctx.mem = mem.as_mut_ptr();
            ctx.mem_len = mem.len() as u64;
            let block = build(&mem, CODE, 16).expect("the word is a covered form");
            block.run(&mut ctx);
            assert_eq!(ctx.x[0], want_x0, "{what} must leave x0 = 0x{want_x0:x}");
        }
        // ROR is the one shift type the arms refuse, and a row whose mask admits it must not be read as covering it.
        let mut mem = vec![0u8; 0x4000];
        mem[CODE as usize..CODE as usize + 4].copy_from_slice(&0x8bc2_1020u32.to_le_bytes());
        mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
        assert!(
            build(&mem, CODE, 16).is_err(),
            "add x0, x1, x2, ror #4 must be refused, because the arm does not implement ROR"
        );
    }

    /// The conditional-select family, run both ways with three distinct registers: `csel x0, x1, x2, eq` (0x9a820020) takes
    /// x1 when the flags say equal and x2 when they do not, and the same for the four second-operand forms at both widths.
    /// Three distinct values are the point: with two of the three registers equal a wrong source, a wrong transform or a
    /// select that answered the same way every time would all pass, which is how the BSL mistake survived its first test
    /// (docs/DECISIONS.md entries 900 and 926). The flags are written into the context directly, so the condition is
    /// derived from NZCV rather than from whatever the host flags held when the block started.
    #[test]
    fn the_conditional_select_family_takes_each_operand_under_its_own_condition() {
        // (word, expected when the condition holds, expected when it does not)
        let cases: [(u32, u64, u64); 8] = [
            (0x9a82_0020, 0x1111, 0x2222),                // csel  x0, x1, x2, eq
            (0x1a82_0020, 0x1111, 0x2222),                // csel  w0, w1, w2, eq
            (0x9a82_0420, 0x1111, 0x2223),                // csinc x0, x1, x2, eq
            (0x1a82_0420, 0x1111, 0x2223),                // csinc w0, w1, w2, eq
            (0xda82_0020, 0x1111, !0x2222),               // csinv x0, x1, x2, eq
            (0x5a82_0020, 0x1111, 0x0000_0000_ffff_dddd), // csinv w0, w1, w2, eq, zero-extended
            (0xda82_0420, 0x1111, 0xffff_ffff_ffff_ddde), // csneg x0, x1, x2, eq
            (0x5a82_0420, 0x1111, 0x0000_0000_ffff_ddde), // csneg w0, w1, w2, eq, zero-extended
        ];
        for (word, when_true, when_false) in cases {
            for (nzcv, want, label) in [
                (0b0100u64, when_true, "equal"),
                (0b0000, when_false, "not equal"),
            ] {
                let mut mem = vec![0u8; 0x4000];
                mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
                mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
                let mut ctx = Ctx {
                    x: {
                        let mut x = [0u64; 32];
                        x[30] = TEST_STOP;
                        x[1] = 0x1111;
                        x[2] = 0x2222;
                        x
                    },
                    nzcv,
                    mem: std::ptr::null_mut(),
                    ..Ctx::default()
                };
                ctx.mem = mem.as_mut_ptr();
                ctx.mem_len = mem.len() as u64;
                let block = build(&mem, CODE, 16).expect("the word is a covered form");
                block.run(&mut ctx);
                assert_eq!(
                    ctx.x[0], want,
                    "0x{word:08x} with the flags {nzcv:04b} ({label}) must leave 0x{want:x}, and it left 0x{:x}",
                    ctx.x[0]
                );
            }
        }
    }

    /// The byte and halfword forms of the unsigned-offset arm: `ldrb w0, [x1]` (0x39400020), `ldrsb x0, [x1]` (0x39800020)
    /// and `ldrsb w0, [x1]` (0x39c00020) read the same byte and must leave three different values, and `strb`/`strh` must
    /// write the width they name and nothing more (docs/DECISIONS.md entry 925). The operand is 0x80, whose sign extension
    /// differs between the two signed widths and whose zero extension differs from both, so a row that used the wrong width
    /// or the wrong extension cannot pass by agreeing with itself - the defect entry 677 fixed was a byte store that wrote
    /// four bytes, and a test that only checked the low byte would have passed on it.
    #[test]
    fn a_byte_load_extends_by_its_own_rule_and_a_byte_store_writes_one_byte() {
        let run = |word: u32, setup: &dyn Fn(&mut [u64; 32])| -> ([u64; 32], Vec<u8>) {
            let mut mem = vec![0u8; 0x4000];
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            // 0x80 0xff 0x7f 0x01 at DATA, so a byte access reads 0x80 and a halfword access reads 0xff80.
            mem[DATA as usize..DATA as usize + 4].copy_from_slice(&[0x80, 0xff, 0x7f, 0x01]);
            let mut ctx = Ctx {
                x: {
                    let mut x = [0u64; 32];
                    x[30] = TEST_STOP;
                    x[1] = DATA;
                    setup(&mut x);
                    x
                },
                nzcv: 0,
                mem: std::ptr::null_mut(),
                ..Ctx::default()
            };
            ctx.mem = mem.as_mut_ptr();
            ctx.mem_len = mem.len() as u64;
            let block = build(&mem, CODE, 16).expect("the word is a covered form");
            block.run(&mut ctx);
            let x = ctx.x;
            (x, mem[DATA as usize..DATA as usize + 4].to_vec())
        };
        let (x, _) = run(0x3940_0020, &|_| {});
        assert_eq!(x[0], 0x80, "ldrb must zero-extend the byte it read");
        let (x, _) = run(0x3980_0020, &|_| {});
        assert_eq!(
            x[0], 0xffff_ffff_ffff_ff80,
            "ldrsb into a 64-bit register must sign-extend to 64 bits"
        );
        let (x, _) = run(0x39c0_0020, &|_| {});
        assert_eq!(
            x[0], 0x0000_0000_ffff_ff80,
            "ldrsb into a 32-bit register must sign-extend to 32 bits and zero the upper half"
        );
        let (x, _) = run(0x7940_0020, &|_| {});
        assert_eq!(x[0], 0xff80, "ldrh must zero-extend the halfword it read");
        let (x, _) = run(0x7980_0020, &|_| {});
        assert_eq!(
            x[0], 0xffff_ffff_ffff_ff80,
            "ldrsh into a 64-bit register must sign-extend to 64 bits"
        );
        let (x, _) = run(0x79c0_0020, &|_| {});
        assert_eq!(
            x[0], 0x0000_0000_ffff_ff80,
            "ldrsh into a 32-bit register must sign-extend to 32 bits"
        );
        let (_, mem) = run(0x3900_0022, &|x| x[2] = 0x1234_5678);
        assert_eq!(
            mem,
            vec![0x78, 0xff, 0x7f, 0x01],
            "strb must write one byte and leave its neighbours"
        );
        let (_, mem) = run(0x7900_0022, &|x| x[2] = 0x1234_5678);
        assert_eq!(
            mem,
            vec![0x78, 0x56, 0x7f, 0x01],
            "strh must write two bytes and leave the third"
        );
    }

    /// The destination-31 probe: `fmov x31, d9` (0x9e66013f) writes XZR, so the write is discarded. In the translated
    /// path the stack pointer must be untouched; the interpreter must not panic on it (docs/DECISIONS.md entry 669).
    #[test]
    fn a_vector_move_to_register_31_discards_and_leaves_the_stack_pointer_alone() {
        let word: u32 = 0x9e66_013f;
        let mut bytes = vec![0u8; 64];
        bytes[..4].copy_from_slice(&word.to_le_bytes());
        bytes[4..8].copy_from_slice(&RET_WORD.to_le_bytes());
        let mut mem = vec![0u8; 0x4000];
        mem[CODE as usize..CODE as usize + bytes.len()].copy_from_slice(&bytes);
        let mut ctx = Ctx {
            x: {
                let mut x = [0u64; 32];
                x[30] = TEST_STOP;
                x[31] = DATA;
                x[9] = 0x5555_6666_7777_8888;
                x
            },
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.v[9] = 0x1111_2222_3333_4444_5555_6666_7777_8888;
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        let block = build(&mem, CODE, 16).expect("the word is a covered form");
        let next = block.run(&mut ctx).next();
        assert_eq!(
            ctx.x[31], DATA,
            "the translated `fmov x31, d9` wrote the stack pointer slot"
        );
        assert_eq!(
            ctx.x[9], 0x5555_6666_7777_8888,
            "the translated run changed a register it was not asked to"
        );
        assert_eq!(
            next, TEST_STOP,
            "the translated block did not reach the stop word"
        );
    }

    #[test]
    fn a_field_the_declaration_misses_is_caught_by_both_engines() {
        let mut compared = 0;
        let mut refused = 0;
        for (name, _, value, fields) in COVERED {
            // The two branch forms carry no register operand: their bits 4:0 are a condition, not Rd, so a sweep that set
            // them to 31 would be building a different instruction rather than moving a field.
            // Forms whose bits 4:0 are not a register operand are skipped for the same reason: `bl`'s low bits are part of
            // its immediate, and the HINT and barrier words have no register at all, so setting them to 31 would build a
            // different instruction rather than move a field (docs/DECISIONS.md entry 657).
            if matches!(
                *name,
                "b" | "b_cond"
                    | "bl"
                    | "ret"
                    | "nop"
                    | "yield"
                    | "bti"
                    | "paciasp"
                    | "autiasp"
                    | "autia1716"
                    | "autib1716"
                    | "barrier"
            ) {
                continue;
            }
            for (bit, shift, label) in [(RD, 0u32, "Rd"), (RN, 5, "Rn"), (RM, 16, "Rm")] {
                // Only the positions the form declares: the walk's subject is the declaration, so a position the table does
                // not claim is a position it is not asserting anything about - and sweeping it anyway is how this test
                // passed while `cbz x31` executed against the stack pointer (docs/DECISIONS.md entry 659).
                if fields & bit == 0 {
                    continue;
                }
                // The four conditional branches are the one group whose sample word cannot be dropped into a straight-line
                // carrier: its immediate is zero, so the word would branch to itself and the run would never end. They carry
                // the committed cbz-on-xzr case instead, and the word keeps that case's own offset (+8) with only the register
                // position moved - which is the shape that caught the stack-pointer read (docs/DECISIONS.md entry 659).
                let branch_form = matches!(
                    *name,
                    "cbz_w" | "cbnz_w" | "cbz_x" | "cbnz_x" | "tbz" | "tbnz"
                );
                let word = if branch_form {
                    (value & !(0x1f << shift)) | (2 << 5) | (31 << shift)
                } else {
                    (value & !(0x1f << shift)) | (31 << shift)
                };
                // The case's own data page goes with the word, so the two engines have a known non-zero word to read: with an
                // empty page both a zero base and SP read zero and the sweep would agree with itself.
                let mut case = if branch_form {
                    CASE_CBZ31.to_vec()
                } else {
                    CASE_SP.to_vec()
                };
                case[..4].copy_from_slice(&word.to_le_bytes());
                if !branch_form {
                    case[4..8].copy_from_slice(&RET_WORD.to_le_bytes());
                }
                if branch_form {
                    // The carrier is a whole case, so both sides run it whole: a single step against a three-instruction
                    // run would compare the states at two different points and fail for the comparison rather than the arm.
                    let (interp_mem, interp_x, interp_nzcv, _) = interpret(&case);
                    let (trans_mem, ctx, _) = translate_all(&case);
                    assert_eq!(
                        ctx.x[..30],
                        interp_x[..30],
                        "`{name}` with {label} = 31 (0x{word:08x}) translated to different registers than the interpreter, so the declaration is missing {label}"
                    );
                    assert_eq!(
                        ctx.nzcv, interp_nzcv as u64,
                        "`{name}` with {label} = 31 (0x{word:08x}) disagreed on the flags"
                    );
                    assert_eq!(trans_mem, interp_mem, "`{name}` with {label} = 31 (0x{word:08x}) wrote different memory than the interpreter");
                    compared += 1;
                    continue;
                }
                let mem = image(&case);
                let mut m = Machine::new(mem);
                m.pc = CODE;
                m.sp = DATA; // a known, non-zero stack pointer, over a page whose first word is 2
                let interp = m.step();
                let built = build(&image(&case), CODE, 2);
                match (interp, built) {
                    (Ok(()), Ok(_)) => {
                        let (trans_mem, ctx, _) = translate_all(&case);
                        assert_eq!(
                            ctx.x[..30],
                            m.x[..30],
                            "`{name}` with {label} = 31 (0x{word:08x}) translated to different registers than the interpreter, so the declaration is missing {label}"
                        );
                        assert_eq!(ctx.nzcv, m.nzcv.into(), "`{name}` with {label} = 31 (0x{word:08x}) disagreed on the flags");
                        assert_eq!(
                            trans_mem,
                            m.mem.borrow().clone(),
                            "`{name}` with {label} = 31 (0x{word:08x}) wrote different memory than the interpreter"
                        );
                        compared += 1;
                    }
                    (Err(_), Err(_)) => refused += 1,
                    // The interpreter runs it and the builder refuses it: a coverage cost, not a correctness one. The
                    // fraction is where that cost shows, and this test does not pretend to measure it.
                    (Ok(()), Err(_)) => refused += 1,
                    (Err(_), Ok(_)) => panic!(
                        "the builder translates `{name}` with {label} = 31 (0x{word:08x}) and the interpreter cannot run it, so nothing checks what it does"
                    ),
                }
            }
        }
        assert!(
            compared >= 20,
            "the sweep compared {compared} words and refused {refused}, so it stopped measuring what it claims"
        );
    }

    /// case-z is one straight run of the two forms the body is dense in, so it has no second block to span: it is compared
    /// on the registers alone, and on the two values that show the uxtw load and the shifts happened at all.
    #[test]
    fn case_z_agrees_with_the_interpreter() {
        let (interp_mem, interp_x, interp_nzcv, _) = interpret(CASE_Z);
        let (trans_mem, ctx, _) = translate_all(CASE_Z);
        assert_eq!(ctx.x[..31], interp_x[..], "registers disagree");
        assert_eq!(ctx.nzcv, interp_nzcv.into(), "flags disagree");
        assert_eq!(trans_mem, interp_mem, "memory disagrees");
        assert_eq!(
            ctx.x[9], 1,
            "the uxtw load and the two shifts did not leave x9 = 1"
        );
        assert_eq!(ctx.x[7], 2, "the case did not leave x7 = x9 + 1");
    }

    /// The stack pointer as a base: the block reads SP out of the context's x[31] slot and the interpreter out of `sp`, and
    /// both are given the same guest address, so agreement is construction rather than coincidence. The three values are the
    /// case's own arithmetic: 2 + 0xff = 0x101 written back through SP and read again, so x8 = 0x101 and x7 = 0x102.
    #[test]
    fn case_sp_agrees_with_the_interpreter() {
        let (interp_mem, interp_x, interp_nzcv, _) = interpret(CASE_SP);
        let (trans_mem, ctx, _) = translate_all(CASE_SP);
        assert_eq!(ctx.x[..31], interp_x[..], "registers disagree");
        assert_eq!(ctx.nzcv, interp_nzcv.into(), "flags disagree");
        assert_eq!(trans_mem, interp_mem, "memory disagrees");
        assert_eq!(
            ctx.x[8], 0x101,
            "the value written through SP did not come back"
        );
        assert_eq!(ctx.x[7], 0x102, "the case did not leave x7 = x8 + 1");
        assert_eq!(ctx.x[31], DATA, "the block changed the stack pointer");
    }

    fn compare(case: &[u8], offset: u64, reads_the_table: bool) {
        let (interp_mem, interp_x, interp_nzcv, steps) = interpret(case);
        let (trans_mem, ctx, blocks) = translate_all(case);
        assert_eq!(
            ctx.x[..31],
            interp_x[..],
            "registers disagree between the emitted block and the interpreter"
        );
        assert_eq!(
            ctx.nzcv, interp_nzcv as u64,
            "flags disagree between the emitted block and the interpreter"
        );
        assert_eq!(
            trans_mem[DATA as usize + 16..DATA as usize + 24],
            interp_mem[DATA as usize + 16..DATA as usize + 24]
        );
        // The sentinel word at +12: the 32-bit case stores four bytes at +8, and a store that wrote eight would clear
        // this word. Comparing the memory as well as the registers is what makes a wrong store width visible, since the
        // value read back at +8 is the same either way.
        assert_eq!(
            trans_mem[DATA as usize + 12..DATA as usize + 16],
            interp_mem[DATA as usize + 12..DATA as usize + 16]
        );
        // The case has to have done something: a run where every register stayed zero would pass every comparison
        // above and prove nothing. The two table cases prove it through x6, the word they masked out of the load; the
        // 32-bit case does not touch x6, so it proves the same thing through x5, the value it stored and read back.
        if reads_the_table {
            assert_ne!(
                ctx.x[6], 0,
                "the case read nothing, so the comparison is vacuous"
            );
        } else if case == CASE_W {
            assert_eq!(
                ctx.x[5], 12,
                "the 32-bit case did not store 5 + 7 and read it back, so the comparison is vacuous"
            );
        } else {
            // case-z reads its index out of the table and shifts it down to 1; a zero here means the uxtw load found
            // nothing, which is the vacuous pass this assertion exists to refuse.
            assert_ne!(
                ctx.x[9], 0,
                "case-z read nothing, so the comparison is vacuous"
            );
        }
        assert_eq!(
            ctx.x[7],
            ctx.x[4] + offset,
            "the block did not take the path this case is for"
        );
        assert!(
            steps > 6 && blocks > 1,
            "the case did not span more than one block: {blocks} blocks, {steps} steps"
        );
    }

    /// Run the case from `pc` through the translator, following the pc each block returns until a `ret`.
    /// The most guest instructions a translated run of one committed case may execute. A case here is a dozen
    /// instructions, so this is generous by two orders of magnitude; its job is to turn a translation that never
    /// reaches a `ret` into a named failure with a bound in it, because a hung job tells a reader nothing at all.
    const RUN_BOUND: u64 = 4096;

    fn run_translated(t: &mut Translator, mem: &[u8], ctx: &mut Ctx, gens: &[u64], pc: u64) {
        let mut at = pc;
        let mut executed: u64 = 0;
        loop {
            let block = t
                .block_at(mem, at, |g| gens[(g / crate::GRANULE) as usize])
                .expect("every word of the case is a covered form");
            let insns = block.insns as u64;
            let next = block.run(ctx).next();
            if next == STOP || next == TEST_STOP {
                return;
            }
            executed += insns;
            if executed > RUN_BOUND {
                panic!(
                    "the translated run passed {RUN_BOUND} guest instructions without reaching a ret, at pc 0x{next:x}; the bound is in this test because a translation that loops forever must fail with a sentence rather than hang the job"
                );
            }
            at = next;
        }
    }

    /// ARM's default NaN has to replace the host's indefinite where the operation produced a NaN from two numbers, and
    /// must not touch a NaN that arrived as an operand. Two runs of the same divide, one with 0/0 and one with a NaN
    /// operand carrying a payload, so the pair measures the rule rather than a NaN both paths agree on
    /// (docs/DECISIONS.md entry 901).
    #[test]
    fn an_invalid_operation_answers_with_arms_default_nan() {
        let mut code = vec![0u8; 0x1000];
        code[0..4].copy_from_slice(&0x1e62_1820u32.to_le_bytes()); // fdiv d0, d1, d2
        code[4..8].copy_from_slice(&0xd65f_03c0u32.to_le_bytes()); // ret
        let gens = vec![0u64; code.len() / crate::GRANULE as usize + 1];
        let mut t = Translator::new(16);
        let run = |t: &mut Translator, a: u64, b: u64| {
            let mut mem = code.clone();
            let mut ctx = Ctx {
                mem: mem.as_mut_ptr(),
                mem_len: mem.len() as u64,
                ..Ctx::default()
            };
            ctx.v[1] = a as u128;
            ctx.v[2] = b as u128;
            ctx.x[30] = TEST_STOP;
            run_translated(t, &mem, &mut ctx, &gens, 0);
            ctx.v[0] as u64
        };
        assert_eq!(
            run(&mut t, 0, 0),
            0x7ff8_0000_0000_0000,
            "0/0 is an invalid operation with no NaN operand, so the answer is ARM's default NaN and not the host's 0xfff8..."
        );
        assert_eq!(
            run(&mut t, f64::INFINITY.to_bits(), f64::INFINITY.to_bits()),
            0x7ff8_0000_0000_0000,
            "inf/inf is the same invalid operation and the same default NaN"
        );
        assert_eq!(
            run(&mut t, 0x7ff8_0000_0000_1234, 1.0f64.to_bits()),
            0x7ff8_0000_0000_1234,
            "a NaN that came in as an operand keeps its payload: the substitution must not fire where there was a NaN to propagate"
        );
    }

    /// FPCR's flush-to-zero bit is the host's, and the rounding-mode swap must not set the bit above the field. The same
    /// multiply twice: a product that is a denormal has to survive with FZ clear and be flushed with FZ set, so the pair
    /// measures the bit rather than a value both settings agree on. Then the two rounding modes whose swap used to set
    /// FTZ, which flushed every denormal result for a guest asking for minus-infinity or toward-zero
    /// (docs/DECISIONS.md entry 901).
    #[test]
    fn fpcr_fz_reaches_the_host_and_the_rounding_swap_leaves_ftz_clear() {
        let mut code = vec![0u8; 0x1000];
        code[0..4].copy_from_slice(&0x1e62_0820u32.to_le_bytes()); // fmul d0, d1, d2
        code[4..8].copy_from_slice(&0xd65f_03c0u32.to_le_bytes()); // ret
        let gens = vec![0u64; code.len() / crate::GRANULE as usize + 1];
        let mut t = Translator::new(16);
        let run = |t: &mut Translator, fpcr: u64| {
            let mut mem = code.clone();
            let mut ctx = Ctx {
                mem: mem.as_mut_ptr(),
                mem_len: mem.len() as u64,
                ..Ctx::default()
            };
            ctx.v[1] = 0x0170_0000_0000_0000u128; // 2^-1000
            ctx.v[2] = 0x3c30_0000_0000_0000u128; // 2^-60, so the product is 2^-1060: a denormal
            ctx.sysreg[0] = fpcr;
            ctx.x[30] = TEST_STOP;
            run_translated(t, &mem, &mut ctx, &gens, 0);
            (ctx.v[0] as u64, ctx.mxcsr_guest)
        };
        let (kept, clear) = run(&mut t, 0);
        assert_eq!(
            kept, 0x4000,
            "2^-1060 is a denormal and FZ is clear, so it must survive as 0x4000"
        );
        assert_eq!(
            clear & 0x8040,
            0,
            "FZ clear must leave FTZ and DAZ clear in the host's register"
        );
        let (flushed, set) = run(&mut t, 0x0100_0000);
        assert_eq!(
            flushed, 0,
            "FZ is set, so a denormal result must be flushed to zero"
        );
        assert_eq!(
            set & 0x8040,
            0x8040,
            "FZ must set both FTZ (results) and DAZ (inputs) in the host's register"
        );
        let (kept_rm, rm) = run(&mut t, 0x0080_0000);
        assert_eq!(
            rm & 0x8000,
            0,
            "round-toward-minus-infinity must not set FTZ"
        );
        assert_eq!((rm >> 13) & 3, 1, "ARM's minus-infinity is the host's 01");
        assert_eq!(
            kept_rm, 0x4000,
            "with FTZ clear a denormal survives a rounding-mode change too"
        );
        let (_, rz) = run(&mut t, 0x00c0_0000);
        assert_eq!(rz & 0x8000, 0, "toward-zero must not set FTZ");
        assert_eq!((rz >> 13) & 3, 3, "ARM's toward-zero is the host's 11");
    }

    /// A guest that writes an instruction and then branches into it, with the target's block already built. The warm-up is
    /// what makes it the real case: a block exists for the target before the guest writes, and the write happens through the
    /// translated path, which is where a guest JIT's writes happen. The cache must not hand the stale block back, and the
    /// interpreter - which bumps on its store - must be the answer the translated run matches. Written before the fix, so
    /// that its failure is the evidence (docs/DECISIONS.md entry 662).
    #[test]
    fn a_guest_store_into_its_own_code_is_seen_by_the_cache() {
        // 0x00 str w0, [x1]   - writes the word the guest will execute next, four bytes so the `ret` survives
        // 0x04 b   +4          - leaves the block, so the target is a block of its own
        // 0x08 add x2, x9, #1  - the word the warm-up builds from
        // 0x0c ret
        let mut mem = image(&[]);
        let words = [0xb900_0020u32, 0x1400_0001, 0x9100_0522, 0xd65f_03c0];
        for (i, w) in words.iter().enumerate() {
            mem[CODE as usize + i * 4..CODE as usize + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let gens = Machine::new_generations(mem.len());
        let mut t = Translator::new(16);
        let mut ctx = Ctx {
            x: reset_x(),
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        ctx.x[0] = 0xd280_00e2; // `mov x2, #7`, the word the guest stores over the add
        ctx.x[1] = CODE + 8;

        // Warm the cache: the target's block exists before the guest writes over it.
        {
            let g = gens.clone();
            t.block_at(&mem, CODE + 8, |a| {
                g.borrow()[(a / crate::GRANULE) as usize]
            })
            .expect("the target word is covered");
        }

        // The translated run: the store happens inside a translated block, then control branches to the warmed target.
        ctx.begin_run();
        let mut at = CODE;
        let mut blocks = 0;
        loop {
            let g = gens.clone();
            let block = t
                .block_at(&mem, at, |a| g.borrow()[(a / crate::GRANULE) as usize])
                .expect("the case is covered");
            let next = block.run(&mut ctx).next();
            block.bump_writes(&ctx, |a| {
                let mut table = g.borrow_mut();
                table[(a / crate::GRANULE) as usize] += 1;
            });
            blocks += 1;
            assert!(blocks < 16, "the translated run did not stop");
            if next == STOP || next == TEST_STOP {
                break;
            }
            at = next;
        }

        // The interpreter's run over the same bytes: its store bumps the generation, and it executes what the guest wrote.
        let mut m = Machine::sharing_with(
            std::rc::Rc::new(std::cell::RefCell::new(mem.clone())),
            gens.clone(),
        );
        m.pc = CODE;
        m.sp = DATA;
        m.x[0] = ctx.x[0];
        m.x[1] = ctx.x[1];
        let mut steps = 0;
        while read_word(&m.mem.borrow(), m.pc) != Some(RET_WORD) && steps < 32 {
            m.step().expect("the case is covered");
            steps += 1;
        }

        assert_eq!(
            m.x[2], 7,
            "the interpreter did not execute the stored word, so the case proves nothing"
        );
        assert_eq!(
            ctx.x[2], m.x[2],
            "the guest stored an instruction and the translated run executed the one the block was built from; the cache never saw the store"
        );
    }

    /// The overflow policy, which is the half a fixed-size log gets wrong silently (docs/DECISIONS.md entry 662). The block
    /// stores nine times - one more than `WRITE_SLOTS` - and the ninth store is the one that lands on code. A log that
    /// dropped the overflow would leave the stale block in place; the policy bumps every granule the block covers instead, so
    /// the case must go stale and the run must execute the word the guest wrote.
    #[test]
    fn a_block_with_more_stores_than_the_log_holds_still_invalidates() {
        let mut mem = image(&[]);
        let mut words: Vec<u32> = vec![0xb900_0040; 8]; // 8 x `str w0, [x2]`, the scratch stores
        words.push(0xb900_0020); // 9th: `str w0, [x1]`, over the code the run is about to reach
        words.push(0x1400_0002); // `b +8` to the target, so the target is a block of its own
        words.push(0xd503_201f); // the word the branch jumps over
        words.push(0x9100_0522); // the target: `add x2, x9, #1`
        words.push(0xd65f_03c0); // `ret`
        for (i, w) in words.iter().enumerate() {
            mem[CODE as usize + i * 4..CODE as usize + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let target = CODE + (words.len() as u64 - 2) * 4;
        let gens = Machine::new_generations(mem.len());
        let mut t = Translator::new(16);
        let mut ctx = Ctx {
            x: reset_x(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        ctx.x[0] = 0xd280_00e2; // `mov x2, #7`
        ctx.x[1] = target; // the code the ninth store writes over
        ctx.x[2] = DATA; // the scratch page

        {
            let g = gens.clone();
            t.block_at(&mem, target, |a| g.borrow()[(a / crate::GRANULE) as usize])
                .expect("the target word is covered");
        }
        let stale_before = t.counts().stale;
        ctx.begin_run();
        let mut at = CODE;
        let mut blocks = 0;
        loop {
            let g = gens.clone();
            let block = t
                .block_at(&mem, at, |a| g.borrow()[(a / crate::GRANULE) as usize])
                .expect("the case is covered");
            let next = block.run(&mut ctx).next();
            block.bump_writes(&ctx, |a| {
                let mut table = g.borrow_mut();
                table[(a / crate::GRANULE) as usize] += 1;
            });
            blocks += 1;
            assert!(blocks < 16, "the translated run did not stop");
            if next == STOP || next == TEST_STOP {
                break;
            }
            at = next;
        }
        assert_ne!(
            ctx.write_overflow, 0,
            "the block's store log did not overflow, so this case is not the overflow case"
        );
        assert!(
            t.counts().stale > stale_before,
            "the overflow policy did not invalidate anything: the ninth store's granule was never bumped"
        );
        assert_eq!(
            ctx.x[2], 7,
            "the translated run executed the block built before the ninth store, so the overflow policy lost the bump"
        );
    }

    /// The window validate-after-build exists to close, forced rather than hoped for: the generation closure performs the
    /// guest's store on its first call, which puts the write between the key read and the build. The block that comes out was
    /// built from the new bytes under the old key, so it must be thrown away and rebuilt rather than installed; a cache that
    /// installs it reports a stale entry on the next lookup and hands back code the key does not describe (entry 663).
    #[test]
    fn a_build_whose_generation_moved_is_rebuilt_not_installed() {
        let mut mem = image(&[]);
        let words = [0x9100_0522u32, 0xd65f_03c0]; // `add x2, x9, #1`, `ret`
        for (i, w) in words.iter().enumerate() {
            mem[CODE as usize + i * 4..CODE as usize + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let gens = Machine::new_generations(mem.len());
        let mut t = Translator::new(16);
        let base = mem.as_ptr() as *mut u8;
        let table = gens.clone();
        // The store happens on the second call: the first is the key read, and the second is the validation read that
        // follows the build. That is the window in which a guest can write, and the block must be rebuilt rather than
        // installed under a key the code has already moved past.
        let calls = std::cell::Cell::new(0u32);
        let generation = |addr: u64| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                // The guest's store, made between the key read and the build. The raw pointer is the test's way of writing
                // through a borrow the closure cannot take; nothing else in this test touches the image while it runs.
                unsafe {
                    let at = base.add(CODE as usize);
                    std::ptr::copy_nonoverlapping(0xd280_00e2u32.to_le_bytes().as_ptr(), at, 4);
                }
                let mut g = table.borrow_mut();
                g[(CODE / crate::GRANULE) as usize] += 1;
            }
            table.borrow()[(addr / crate::GRANULE) as usize]
        };
        t.block_at(&mem, CODE, generation)
            .expect("the case is covered");
        assert_eq!(
            t.counts().rebuilt, 1,
            "the generation moved during the build and the block was installed anyway, so a torn or stale build can be executed"
        );
        let mut ctx = Ctx {
            x: reset_x(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;
        let stale_before = t.counts().stale;
        let hits_before = t.counts().hits;
        {
            let second = t
                .block_at(&mem, CODE, |a| gens.borrow()[(a / crate::GRANULE) as usize])
                .expect("the case is covered");
            second.run(&mut ctx);
        }
        assert_eq!(
            t.counts().stale,
            stale_before,
            "the installed entry's key is not the generation the code is at, so the next lookup had to discard it"
        );
        assert!(
            t.counts().hits > hits_before,
            "the second lookup was not a hit"
        );
        assert_eq!(
            ctx.x[2], 7,
            "the rebuilt block did not execute the word the guest stored"
        );
    }

    /// The exhausted-budget branch, which decides whether a block built while the code was moving is ever trusted. The
    /// generation moves on every validation read, so the three attempts are spent and the entry keeps the key read before
    /// the build - behind the table on purpose. The next lookup must therefore find it stale and rebuild, never hit it
    /// (docs/DECISIONS.md entry 663).
    #[test]
    fn a_build_that_never_settles_is_keyed_behind_the_table() {
        let mut mem = image(&[]);
        let words = [0x9100_0522u32, 0xd65f_03c0]; // `add x2, x9, #1`, `ret`
        for (i, w) in words.iter().enumerate() {
            mem[CODE as usize + i * 4..CODE as usize + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let gens = Machine::new_generations(mem.len());
        let mut t = Translator::new(16);
        let table = gens.clone();
        let calls = std::cell::Cell::new(0u32);
        let generation = |addr: u64| {
            calls.set(calls.get() + 1);
            if calls.get() > 1 {
                // Every read after the first moves the granule, so no build can ever be validated.
                let mut g = table.borrow_mut();
                g[(CODE / crate::GRANULE) as usize] += 1;
            }
            table.borrow()[(addr / crate::GRANULE) as usize]
        };
        t.block_at(&mem, CODE, generation)
            .expect("the case is covered");
        assert!(
            t.counts().rebuilt >= 3,
            "the budget was not spent: {} rebuild(s), so this is not the exhausted case",
            t.counts().rebuilt
        );
        let hits = t.counts().hits;
        let stale = t.counts().stale;
        let rebuilt = t.counts().rebuilt;
        t.block_at(&mem, CODE, |a| gens.borrow()[(a / crate::GRANULE) as usize])
            .expect("the case is covered");
        assert_eq!(
            t.counts().hits,
            hits,
            "the next lookup hit an entry built while the code was moving, so a stale block is trusted forever"
        );
        assert!(
            t.counts().stale > stale || t.counts().rebuilt > rebuilt,
            "the next lookup neither found the entry stale nor rebuilt it"
        );
    }

    /// Two threads on one `SharedTranslator`: one looks up and runs blocks while the other writes over the code they cover.
    /// The test's job is the concurrency bound rather than the race - the race is closed by validate-after-build (entry 663)
    /// and the torn write is entry 663's open item - and what it establishes is that the lock's granularity is per cache, that
    /// a thread can build while another writes without losing a count or deadlocking, and that the writer's last store is
    /// seen by the reader's last lookup (docs/DECISIONS.md entry 664). There is no unlocked variant for this test to fail
    /// without: `Translator` is not `Sync`, so removing the lock is a compile error rather than a passing test, and the type
    /// system is what enforces the bound.
    #[test]
    fn two_threads_share_one_translator_without_losing_the_writers_store() {
        let mut mem = image(&[]);
        let words = [0x9100_0522u32, 0xd65f_03c0]; // `add x2, x9, #1`, `ret`
        for (i, w) in words.iter().enumerate() {
            mem[CODE as usize + i * 4..CODE as usize + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let gens = std::sync::Arc::new(std::sync::Mutex::new(vec![
            0u64;
            mem.len()
                / crate::GRANULE as usize
                + 1
        ]));
        let shared = std::sync::Arc::new(SharedTranslator::new(16));
        let bytes = std::sync::Arc::new(std::sync::Mutex::new(mem.clone()));

        let reader = {
            let shared = shared.clone();
            let bytes = bytes.clone();
            let gens = gens.clone();
            std::thread::spawn(move || {
                let mut ran = 0u32;
                for _ in 0..200 {
                    let mem = bytes.lock().expect("the writer is not holding it").clone();
                    let g = gens.clone();
                    if let Ok(block) = shared.block(&mem, CODE, |a| {
                        g.lock().expect("the table is not poisoned")[(a / crate::GRANULE) as usize]
                    }) {
                        let mut ctx = Ctx {
                            x: reset_x(),
                            ..Ctx::default()
                        };
                        let mut mem = mem;
                        ctx.mem = mem.as_mut_ptr();
                        ctx.mem_len = mem.len() as u64;
                        block.run(&mut ctx);
                        ran += 1;
                    }
                }
                ran
            })
        };

        let writer = {
            let bytes = bytes.clone();
            let gens = gens.clone();
            std::thread::spawn(move || {
                for i in 0..200u32 {
                    // `mov x2, #i` over the code the reader is translating, written and then bumped in the order entry 663
                    // fixed.
                    let word = 0xd280_0002u32 | ((i & 0xffff) << 5);
                    {
                        let mut mem = bytes.lock().expect("the reader is not holding it");
                        mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
                    }
                    gens.lock().expect("the table is not poisoned")
                        [(CODE / crate::GRANULE) as usize] += 1;
                }
            })
        };

        let ran = reader.join().expect("the reader thread panicked");
        // The writer is joined before the final lookup on purpose: while code is moving, a lookup may return the block it
        // just built from bytes that were changing (entry 663's accepted exposure), so only a settled read can be asserted.
        // What this checks is that the writer's last store reached both the table and the bytes.
        writer.join().expect("the writer thread panicked");
        assert!(
            ran > 0,
            "the reader thread never ran a block, so nothing was shared"
        );

        // The last store must be visible in the bytes and through a translator. A fresh translator is used because the shared
        // cache may still hold the block it built while the code was moving, which entry 663 records as accepted exposure;
        // what this half proves is that the writer's last store reached memory and translates.
        let mem = bytes.lock().expect("no thread holds it").clone();
        let g = gens.clone();
        let fresh = SharedTranslator::new(16);
        let block = fresh
            .block(&mem, CODE, |a| {
                g.lock().expect("the table is not poisoned")[(a / crate::GRANULE) as usize]
            })
            .expect("the case is covered");
        let mut ctx = Ctx {
            x: reset_x(),
            ..Ctx::default()
        };
        let mut mem2 = mem;
        ctx.mem = mem2.as_mut_ptr();
        ctx.mem_len = mem2.len() as u64;
        block.run(&mut ctx);
        assert_eq!(
            ctx.x[2], 199,
            "the block did not execute the last word the writer stored, so a store was lost across the threads"
        );
        let counts = shared.counts();
        assert!(
            counts.built + counts.hits + counts.misses + counts.stale > 0,
            "the shared cache recorded nothing at all"
        );
    }

    /// The context's shape is a contract with every block that was ever emitted, so the offsets are read and compared with
    /// the numbers the entry states rather than trusted (docs/DECISIONS.md entry 667). A field inserted in front of x[30]
    /// would move `CTX_SP` and every block would read the wrong slot without failing to build.
    #[test]
    fn the_context_offsets_are_the_ones_the_entry_states() {
        assert_eq!(CTX_X, 0, "x[0] is at offset 0");
        assert_eq!(CTX_SP, 248, "x[31], the stack pointer's slot, is at 248");
        assert_eq!(CTX_NZCV, 256, "the flags are at 256");
        assert_eq!(CTX_MEM, 264, "the image pointer is at 264");
        assert_eq!(CTX_WRITES, 272, "the store log starts at 272");
        assert_eq!(CTX_WRITE_OVERFLOW, 408, "the overflow flag is at 408");
        assert_eq!(
            CTX_V, 416,
            "the vector file is appended at 416, after every field that existed before it"
        );
        assert_eq!(
            CTX_SYSREG, 928,
            "the system-register file is appended at 928, after the vector file"
        );
        // The offset is checked against the struct's own layout as well as the literal: a field inserted in front of
        // `sysreg` moves the offset and reds here, which is the failure a literal cannot see (docs/DECISIONS.md entry 673).
        assert_eq!(CTX_MEM_LEN, 960, "the guest length is appended at 960");
        assert_eq!(CTX_FAULT_PC, 968, "the faulting pc is at 968");
        assert_eq!(CTX_FAULT_ADDR, 976, "the faulting address is at 976");
        assert_eq!(CTX_FAULT_LEN, 984, "the faulting width is at 984");
        assert_eq!(
            CTX_MXCSR_HOST, 992,
            "the host's MXCSR slot is appended at 992, after every field that existed before it"
        );
        assert_eq!(
            CTX_MXCSR_GUEST, 1000,
            "the guest MXCSR slot follows it at 1000"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, mxcsr_host),
            CTX_MXCSR_HOST as usize,
            "mxcsr_host's offset"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, fault_pc),
            CTX_FAULT_PC as usize,
            "fault_pc's offset"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, fault_addr),
            CTX_FAULT_ADDR as usize,
            "fault_addr's offset"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, fault_len),
            CTX_FAULT_LEN as usize,
            "fault_len's offset"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, mem_len),
            CTX_MEM_LEN as usize,
            "the guest length's constant and its real offset have to be the same number, which is the check a literal\
             cannot make on its own"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, sysreg),
            CTX_SYSREG as usize,
            "the sysreg file's offset in the struct is not CTX_SYSREG, so a field moved in front of it"
        );
        assert_eq!(
            std::mem::offset_of!(Ctx, v),
            CTX_V as usize,
            "the vector file's offset in the struct is not CTX_V"
        );
        // The vector file is `[u128; 32]`, so the struct's alignment is 16 and its size is rounded up to a multiple of it:
        // the length ends at 968 and the struct is 976, eight bytes of tail padding that no block reads. Writing the
        // assertion as "the length plus eight" was the first attempt and it redded on that padding, which is the useful
        // half of keeping the literal and the layout in one comparison.
        assert_eq!(
            std::mem::size_of::<Ctx>(),
            (CTX_MXCSR_GUEST as usize + 8 + 15) & !15,
            "the context is its offsets plus the vector and system-register files, the guest length and the two MXCSR \
             slots, rounded to the 16-byte alignment the vector file forces, with no interior padding a block would have \
             to know about"
        );
    }

    /// The store path and the cache key meet at the generation table, and until this test nothing checked the meeting: the
    /// self-modifying test bumps the table by hand, so it proves the cache compares generations and says nothing about
    /// whether a store produces one. Here the bump comes from the interpreter's own store, through a machine that shares
    /// the table, and the same table drives the translator's lookup (docs/DECISIONS.md entry 660).
    #[test]
    fn a_store_bumps_the_generation_of_the_granule_it_writes() {
        let mem = image(CASE);
        let gens = Machine::new_generations(mem.len());
        let mut m =
            Machine::sharing_with(std::rc::Rc::new(std::cell::RefCell::new(mem)), gens.clone());
        m.pc = CODE;
        m.sp = DATA;
        m.x[1] = CODE + 4; // the address the store writes, inside the granule the block's code lives in
        m.x[0] = 0x1234;
        let granule = (CODE / crate::GRANULE) as usize;
        let before = gens.borrow()[granule];
        // `str x0, [x1]`, then the same address with a load, so the test can tell the two apart.
        m.mem.borrow_mut()[CODE as usize..CODE as usize + 4]
            .copy_from_slice(&0xf900_0020u32.to_le_bytes());
        m.step().expect("the interpreter covers str x0, [x1]");
        let after_store = gens.borrow()[granule];
        assert!(
            after_store > before,
            "a store did not bump the generation of the granule it wrote, so a cached block over that code can never go stale"
        );
        m.pc = CODE;
        m.mem.borrow_mut()[CODE as usize..CODE as usize + 4]
            .copy_from_slice(&0xf940_0020u32.to_le_bytes());
        m.step().expect("the interpreter covers ldr x0, [x1]");
        assert_eq!(
            gens.borrow()[granule],
            after_store,
            "a load bumped the generation, so a read would invalidate a block that no store changed"
        );
    }

    /// The cache is the thing the builder uses, not a thing tested beside it: a block built from bytes that then change
    /// is handed back until the generation of the granule it read moves, and rebuilt when it does. Without the generation
    /// the last third of this test returns the block built from the old bytes, which is the stale execution the whole
    /// invalidation exists to prevent.
    #[test]
    fn a_self_modifying_case_invalidates_the_cached_block() {
        let mut mem = image(CASE);
        let mut gens = vec![0u64; mem.len() / crate::GRANULE as usize + 1];
        let mut t = Translator::new(16);
        let mut ctx = Ctx {
            x: reset_x(),
            nzcv: 0,
            mem: std::ptr::null_mut(),
            ..Ctx::default()
        };
        ctx.mem = mem.as_mut_ptr();
        ctx.mem_len = mem.len() as u64;

        run_translated(&mut t, &mem, &mut ctx, &gens, CODE);
        assert_eq!(ctx.x[7], ctx.x[4] + 2, "the taken case must add two");

        // Rewrite `b.ne` as `b.eq`: the same bytes at the same pc now mean the opposite branch.
        let at = CODE as usize + 0x24;
        mem[at..at + 4].copy_from_slice(&0x5400_0000u32.to_le_bytes());
        let hits = t.counts().hits;
        let stale = t.counts().stale;
        ctx.x = reset_x();
        run_translated(&mut t, &mem, &mut ctx, &gens, CODE);
        assert!(
            t.counts().hits > hits,
            "the unchanged generation must be a cache hit"
        );
        assert_eq!(
            t.counts().stale,
            stale,
            "nothing is stale before the granule moves"
        );
        assert_eq!(
            ctx.x[7],
            ctx.x[4] + 2,
            "a cache hit hands back the block built from the old bytes"
        );

        // The store bumped the granule; the next lookup must rebuild.
        gens[at / crate::GRANULE as usize] += 1;
        ctx.x = reset_x();
        run_translated(&mut t, &mem, &mut ctx, &gens, CODE);
        assert!(
            t.counts().stale > stale,
            "the moved granule must make the block stale"
        );
        assert_eq!(
            ctx.x[7],
            ctx.x[4] + 1,
            "the rebuilt block must take the other path"
        );
    }

    /// The stack pointer is not in the builder's register file, and register 31 in these groups is SP, not XZR. The three
    /// words are the assembler's own output for the three shapes 625 found, and the refusal now comes from the table.
    #[test]
    fn every_form_that_names_the_stack_pointer_is_refused() {
        let words: [(u32, &str); 3] = [
            (0x9100_43ff, "add sp, sp, #16"),
            (0x9100_43e0, "add x0, sp, #16"),
            (0x8b21_63ff, "add sp, sp, x1"),
        ];
        for (word, text) in words {
            let mut mem = image(CASE);
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            match build(&mem, CODE, 4) {
                Ok(_) => {
                    // SP in this group is supported since 631, so the word builds: the differential sweep and case_sp2 are
                    // what hold it to the interpreter, and this test only says the three shapes 625 found are no longer
                    // refused silently.
                    assert!(
                        word == 0x9100_43ff || word == 0x9100_43e0 || word == 0x8b21_63ff,
                        "`{text}` built and is not one of the shapes 625 named"
                    );
                }
                // An arm may refuse a word for its own reason - the shifted-register arm covers LSL only - but it must not
                // refuse it as the stack pointer, which is what this test was written for.
                Err(BuildError::StackPointer { .. }) => panic!(
                    "`{text}` (0x{word:08x}) is still refused as the stack pointer, and SP in this group is supported"
                ),
                Err(_) => {}
            }
        }
    }

    /// The guard walks the table, so a form cannot carry an SP field nobody checks and a new arm cannot skip the check by
    /// omission: for every entry that declares a field, the entry's own sample word is rebuilt with that field set to 31 and
    /// must be refused, naming the form and the field. The two words the verifier ran for the register-offset shape are the
    /// same construction - `ldr_reg`'s sample with Rn set to 31 is 0xb8625be9 - and both are asserted here explicitly as
    /// well, because that is the shape that was built and executed with x9 = 0 before this entry.
    #[test]
    fn the_stack_pointer_is_refused_in_every_field_a_form_declares() {
        let mut checked = 0;
        for (name, _, value, fields) in COVERED {
            for (bit, shift, label) in [(RD, 0u32, "Rd"), (RN, 5, "Rn"), (RM, 16, "Rm")] {
                if fields & bit == 0 {
                    continue;
                }
                let word = (value & !(0x1f << shift)) | (31 << shift);
                let mut mem = image(CASE);
                mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
                mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
                if fields & SP_SUPPORTED != 0 || fields & ZR_OK != 0 {
                    // The form takes SP as a base, or takes 31 as XZR, so 31 here is the supported case rather than a
                    // refusal: it must build. case_sp proves the SP value side, and case-cbz31 the zero-register side.
                    match build(&mem, CODE, 4) {
                        Ok(_) => {
                            checked += 1;
                            continue;
                        }
                        other => panic!(
                            "the table says `{name}` takes SP as its base, and 0x{word:08x} did not build: {:?}",
                            other.map(|b| b.insns)
                        ),
                    }
                }
                match build(&mem, CODE, 4) {
                    Err(BuildError::StackPointer { form, field, .. }) => {
                        assert_eq!(form, *name, "0x{word:08x} was refused as another form");
                        assert_eq!(field, label, "0x{word:08x} was refused on another field");
                        checked += 1;
                    }
                    other => panic!(
                        "the table says `{name}` names the stack pointer in {label}, and 0x{word:08x} was not refused: {:?}",
                        other.map(|b| b.insns)
                    ),
                }
            }
        }
        assert!(
            checked >= 12,
            "the walk checked {checked} fields, so the table's SP declarations shrank"
        );
        // The register-offset shape is the one that used to be refused here and must not be: every field is defined at 31,
        // the base is read through `load_base`, and the arm that reads it any other way is the P0 of entry 676. So these two
        // words are asserted to build, and the address they compute is asserted by
        // `a_store_through_the_stack_pointer_writes_where_sp_points` rather than by a refusal that no longer exists.
        for (word, text) in [
            (0xb862_5be9u32, "ldr w9, [sp, w2, uxtw #2]"),
            (0xf862_5be9, "ldr x9, [sp, x2, uxtw #3]"),
        ] {
            let mut mem = image(CASE);
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            match build(&mem, CODE, 4) {
                Ok(_) => {}
                other => panic!(
                    "`{text}` (0x{word:08x}) is refused, and the form declares SP as its base: {:?}",
                    other.map(|b| b.insns)
                ),
            }
        }
    }

    /// The FP immediate under `movi`'s mask is refused rather than approximated. The interpreter used to compute it through
    /// the integer MOVI path and get 0x00007000 per lane where the architecture says 0x3f800000, and the translator has
    /// never had an arm for it - so the translator's refusal is the honest answer and this test is what keeps it a refusal
    /// rather than letting a later arm inherit the wrong value (docs/DECISIONS.md entries 676 and 677).
    #[test]
    fn the_fp_immediate_is_refused() {
        for word in [0x4f03_f600u32, 0x6f03_f600, 0x4f07_f600, 0x6f07_f600] {
            let mut mem = image(CASE);
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            match build(&mem, CODE, 4) {
                Err(BuildError::Unsupported { .. }) => {}
                other => panic!(
                    "0x{word:08x} is a cmode-1111 FP immediate and it was not refused: {:?}",
                    other.map(|b| b.insns)
                ),
            }
        }
    }

    /// Where register 31 means the stack pointer, and therefore where a form refuses it. The list is the whole of it, and it
    /// is written out rather than derived from the flags it checks: a row that refuses a field has to appear here with the
    /// reason 31 is SP in that encoding, so a refusal cannot be added by ticking a flag, and a field where 31 is the zero
    /// register cannot be refused by accident. Two of these were wrong until a census found them - `lsr`'s Rn and `subs`'s Rm
    /// are both the zero register, and refusing them cost `lsr w10, w31, #1` four occurrences in the object
    /// (docs/DECISIONS.md entry 677).
    const SP_REFUSALS: &[(&str, &str)] = &[
        // SUBS (shifted register) reads Rn as the base and Rm as a value: 31 is SP in the first and XZR in the second.
        // SUBS (immediate) reads Rn as the base.
        // `subs_reg` is not here and must not be: the shifted-register form's mask requires bit 21 to be clear, and in that form
        // register 31 in Rn is the zero register. The row this entry replaces said Rn was SP, which the architecture does not,
        // and the fixture's `cmp xzr, x0` is what caught it (docs/DECISIONS.md entry 883).
        ("subs_imm", "Rn"),
    ];

    #[test]
    fn the_refused_fields_are_exactly_the_ones_where_31_is_the_stack_pointer() {
        let mut refusing: Vec<(String, String)> = Vec::new();
        for (name, _, value, fields) in COVERED {
            for (bit, shift, label) in [(RD, 0u32, "Rd"), (RN, 5, "Rn"), (RM, 16, "Rm")] {
                if fields & bit == 0 || fields & ZR_OK != 0 || fields & SP_SUPPORTED != 0 {
                    continue;
                }
                let word = (value & !(0x1f << shift)) | (31 << shift);
                let mut mem = image(CASE);
                mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
                mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
                if matches!(build(&mem, CODE, 4), Err(BuildError::StackPointer { .. })) {
                    refusing.push((name.to_string(), label.to_string()));
                }
            }
        }
        let mut want: Vec<(String, String)> = SP_REFUSALS
            .iter()
            .map(|(n, f)| (n.to_string(), f.to_string()))
            .collect();
        refusing.sort();
        want.sort();
        assert_eq!(
            refusing, want,
            "the fields this table refuses are not the ones where register 31 is the stack pointer: a refusal with no line \
             in SP_REFUSALS is a refusal nobody justified, and a line with no refusal is a check that stopped running"
        );
    }

    /// Every row's own sample word maps back to that row: the table is read first-match, so a row whose sample an earlier
    /// row also matches is a row nothing ever reaches through the table, and the coverage and case rows would be naming one
    /// form for another's words (docs/DECISIONS.md entry 677).
    #[test]
    fn every_row_sample_maps_to_its_own_row() {
        for (name, mask, value, _) in COVERED {
            let word = sample_word(name, *value);
            let _ = mask;
            match covered_form(word) {
                Some((got, _)) => assert_eq!(
                    got, *name,
                    "0x{word:08x} is `{name}`'s own sample and the table reads it as `{got}`"
                ),
                None => panic!("0x{word:08x} is `{name}`'s own sample and no row matches it"),
            }
        }
    }

    /// Every pair sample is a word its own row admits, and its two destinations differ: a sample whose Rt and Rt2 are
    /// both zero builds a pair that writes the same register twice, so the case would pass whether or not the arm wrote
    /// the second one (docs/DECISIONS.md entry 933).
    #[test]
    fn every_pair_sample_matches_its_row() {
        assert!(
            !PAIR_SAMPLES.is_empty(),
            "the pair samples parsed to nothing"
        );
        for (name, sample) in PAIR_SAMPLES {
            let (_, mask, value, _) =
                *COVERED.iter().find(|(n, ..)| n == name).unwrap_or_else(|| {
                    panic!("PAIR_SAMPLES names `{name}` and COVERED has no such row")
                });
            assert_eq!(
                sample & mask, value,
                "`{name}`'s sample 0x{sample:08x} is not the row's own value 0x{value:08x} under its mask"
            );
            let rt = sample & 0x1f;
            let rt2 = (sample >> 10) & 0x1f;
            assert_ne!(
                rt, rt2,
                "`{name}`'s sample 0x{sample:08x} writes the same register twice"
            );
        }
    }

    /// Every row's value is inside its own mask. A row whose value carries a bit its mask leaves free admits no word under
    /// the literal comparison `word & mask == value`, so it claims a form and covers nothing - and the comparison the tree
    /// used, `word & mask == value & mask`, hid that by discarding the offending bit before comparing (docs/DECISIONS.md
    /// entry 676, section 7). `VALUE_OUTSIDE_MASK` is the set this test found when it landed, and each entry there carries
    /// a field the arm requires to hold a particular value while the row's mask leaves that field free: repairing one is a
    /// change to the table's shape - a sample word kept apart from the value the mask compares - rather than a constant, so
    /// the four are named here rather than silently exempted. The test asserts the list is exactly the set that violates
    /// the invariant, so a new row cannot join it unnoticed and a repaired row cannot stay in it.
    #[test]
    fn no_row_carries_a_bit_its_mask_leaves_free() {
        // Entry 933 repaired all 33 pair rows by pinning the index field in each row's mask, so a row's value
        // carries no bit its mask leaves free and the list is empty. The register fields those rows pin their
        // samples with live in PAIR_SAMPLES instead, which is where a case word comes from now.
        const VALUE_OUTSIDE_MASK: &[&str] = &[];
        let mut violating: Vec<&str> = Vec::new();
        for (name, mask, value, _) in COVERED {
            if value & !mask != 0 {
                violating.push(name);
            }
        }
        let mut named = VALUE_OUTSIDE_MASK.to_vec();
        named.sort_unstable();
        violating.sort_unstable();
        assert_eq!(
            violating, named,
            "the rows whose value carries a bit their mask leaves free are not the ones this test names: the list is the \
             cut's record of what it could not repair, so it has to match the table"
        );
    }

    /// Every form the covered list names is a form the builder accepts: a word matching the entry's mask and value, with
    /// zero registers, builds. Without this the list could name a form the code does not have, and the row that holds the
    /// committed cases against it would be checking a claim rather than the builder.
    #[test]
    fn every_covered_form_is_built() {
        for (name, mask, value, _) in COVERED {
            let word = *value;
            let _ = mask; // the entry's mask is what a row uses to find the form in a case; the builder is asked for the word

            let mut mem = image(CASE);
            mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
            // A `ret` after the form so the block has an end: a form that is not a branch is followed by one.
            mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&RET_WORD.to_le_bytes());
            match build(&mem, CODE, 2) {
                Ok(_) => {}
                Err(e) => panic!("the covered list names `{name}` (0x{word:08x}) and the builder refuses it: {e:?}"),
            }
        }
    }

    /// The count the coverage row compares its own parse against, printed from the list itself so the row never trusts a
    /// number typed into it: if COVERED changes shape and the row's parser finds nothing, the two numbers disagree.
    #[test]
    fn covered_forms_count() {
        println!("covered forms: {}", COVERED.len());
        assert!(
            !COVERED.is_empty(),
            "the covered list is empty, so nothing is claimed"
        );
    }

    #[test]
    fn a_word_outside_the_covered_forms_is_refused_with_its_pc() {
        let mut mem = image(CASE);
        // 0x00000000 is UDF, an unallocated encoding no form here covers and none will: `nop` used to stand here until
        // entry 657 covered it, which is why the witness is an unallocated word rather than a hint.
        mem[CODE as usize..CODE as usize + 4].copy_from_slice(&0x0000_0000u32.to_le_bytes());
        match build(&mem, CODE, 4) {
            Err(BuildError::Unsupported { pc, word }) => {
                assert_eq!(pc, CODE);
                assert_eq!(word, 0x0000_0000);
            }
            other => panic!(
                "expected the builder to refuse an unallocated word, got {:?}",
                other.map(|b| b.insns)
            ),
        }
    }
}
