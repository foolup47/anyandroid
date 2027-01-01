// Rung B1 fixture, bundles B1a and B1b: the integer data-processing, bitfield, branch and load/store
// groups of docs/PLAN-M6.md section 4. One blob, run twice: once by the oracle and once by this crate's
// interpreter, at the same addresses, so the comparison is of results and not of two builds.
//
// Every case is a function that takes its inputs in x0..x7 and returns with the flags it left, and every
// case touches only x0..x7 and its own scratch area, so a case cannot depend on what another case did.
//
// The case name carries its group: `case_<group>_<what>`. The row prints the groups it covered and fails
// if one of the groups in this class has no case, so coverage is a list of groups and not a case count.
//
// The program writes the eight registers and the condition flags of each case to stdout as 72
// little-endian bytes, which is the whole of the oracle's output: no libc, no formatting, nothing that
// could differ between the two runners except the arithmetic.

    .include "data-ranges.inc"
    .text
    .global _start

// Load the inputs, call the case, capture x0..x7 and nzcv, advance the output pointer.
.macro CASE fn
    adr x9, in
    ldp x0, x1, [x9, #0]
    ldp x2, x3, [x9, #16]
    ldp x4, x5, [x9, #32]
    ldp x6, x7, [x9, #48]
    bl \fn
    mrs x10, nzcv
    stp x0, x1, [x12, #0]
    stp x2, x3, [x12, #16]
    stp x4, x5, [x12, #32]
    stp x6, x7, [x12, #48]
    str x10, [x12, #64]
    add x12, x12, #72
.endm

_start:
    adr x12, out
    CASE case_dpimm_addsub
    CASE case_dpimm_logic
    CASE case_dpimm_movwide
    CASE case_bitfield_shift
    CASE case_bitfield_extract
    CASE case_dpreg_arith
    CASE case_dpreg_arith32
    CASE case_dpreg_cond
    CASE case_dpreg_muldiv
    CASE case_branch_cond
    CASE case_branch_call
    CASE case_ldstimm_widths
    CASE case_ldstimm_index
    CASE case_ldstreg
    CASE case_ldstpair
    CASE case_fp_pair_d
    CASE case_fp_single_d
    CASE case_fp_unaligned_q
    CASE case_ldstlit
    CASE case_dpreg_extend
    CASE case_dpimm_ccmp
    CASE case_bitfield_insert
    CASE case_dpimm_sp_ext
    CASE case_dp1src_rev
    CASE case_dpimm_sp
    CASE case_branch_ge

    // write(1, out, 72 * cases)
    mov x0, #1
    adr x1, out
    mov x2, #(72 * 23)
    mov x8, #64
    svc #0

    // exit(0)
    mov x0, #0
    mov x8, #93
    svc #0

// Data processing, immediate: add/subtract with and without flags, including the shifted imm12 form.
// Left shifts, both widths: `lsl w9, w9, #16` and `lsl x9, x9, #16` are UBFM with the fields the right shift does not
// use, and the translator refused them until this cut (docs/DECISIONS.md entry 909). The value is put in the high half
// first, so the W form's zero-extension and the X form's full-width shift are different numbers and the case tells them
// apart rather than comparing two shifts that happen to agree.
// compare: x1 x2 x3
case_lsl_imm:
    mov x1, #0x1234
    lsl x1, x1, #40
    add x1, x1, #0x567
    lsl w2, w1, #16
    lsl x3, x1, #16
    ret

// compare: x1 x2 x3 x4 x5
case_dpimm_addsub:
    mov x1, #0x123
    add x2, x0, #0x456
    subs x3, x2, #0x23
    add x4, x3, #0xfff, lsl #12
    adds x5, x1, #1
    ret

// Subtract immediate, which had no row in the table at all: add_imm's mask includes bit 30, so every one of these matched
// no row and was refused (docs/DECISIONS.md entry 687). The unshifted and shifted forms, with and without flags.
// compare: x1 x2 x3 x4 x5
case_dpimm_subimm:
    mov x1, #0x456
    sub x2, x1, #0x56
    sub w3, w2, #0x10
    sub x4, x1, #1
    sub w5, w4, #0x100
    ret

// Data processing, immediate: the two sub-immediate forms entry 689 added - the shifted immediate (sh = 1, imm12 << 12)
// and `subs` with a general Rd, which stores the result and sets the flags where the compare form sets them and stores
// nothing.
// compare: x1 x2 x3 x4 x5
case_dpimm_subimm_shifts:
    mov x1, #0x3000
    sub x2, x1, #0x1, lsl #12
    subs x3, x2, #0x1000
    subs x4, x1, #0x1, lsl #12
    mov x5, #0x3000
    subs x5, x5, #0x2000
    ret

// Branching: the indirect forms entry 692 added - a computed target, and a call through a register that leaves pc+4 in
// x30. The landing and call labels are not `case_` names because a `case_` label is a case to the pair.
// compare: x1 x2 x3
case_branch_indirect:
    mov x11, x30
    adr x9, ind_landing
    br x9
    mov x1, #0xdead
ind_landing:
    mov x1, #0x11
    adr x10, ind_call
    blr x10
    mov x2, #0x22
    mov x30, x11
    ret
ind_call:
    mov x3, #0x33
    ret

// BLR reads its target before it writes the link register: with x30 holding the target's address, `blr x30` must jump
// to the OLD x30 and leave PC+4 behind. The case states the expectation rather than leaving it to the pair, because the
// pair compares two engines and both engines had this wrong: x2 is x30 minus the address of the instruction after the
// blr, which is 0 only when the link register holds PC+4, and x1 is 0x21 only when control arrived at the old x30.
// compare: x1 x2
case_branch_blr_x30:
    mov x11, x30
    adr x9, blr_x30_target
    mov x30, x9
    adr x10, blr_x30_after
    blr x30
blr_x30_after:
    mov x1, #0xbad
    mov x30, x11
    ret
blr_x30_target:
    mov x1, #0x21
    sub x2, x30, x10
    mov x30, x11
    ret

// Data processing, immediate: logical with ands, over masks that exercise the bitmask decoder at
// several element sizes, and a 32-bit form.
// compare: x1 x2 x3 x4 x5
case_dpimm_logic:
    and x1, x0, #0xff
    orr x2, x0, #0xf0f0f0f0f0f0f0f0
    eor x3, x2, #0xffff0000ffff0000
    ands x4, x3, #0x8000000000000001
    and w5, w0, #0x3
    ret

// Data processing, immediate: move wide in all three forms.
// compare: x1 x2 x3
case_dpimm_movwide:
    movz x1, #0x1234
    movk x1, #0xabcd, lsl #16
    movn x2, #0
    movz x3, #0xffff, lsl #48
    ret

// Bitfield: the immediate shift aliases, which are UBFM and SBFM with immr above imms.
// compare: x1 x2 x3 x4 x5
case_bitfield_shift:
    lsl x1, x0, #4
    lsr x2, x1, #8
    asr x3, x0, #16
    lsl w4, w0, #3
    asr w5, w0, #7
    ret

// Bitfield: extract forms, both signednesses, and a field that does not reach the top of the register.
// compare: x1 x2 x3 x4 x5 x6 x7
case_bitfield_extract:
    ubfx x1, x0, #8, #16
    sbfx x2, x0, #8, #16
    ubfiz x3, x0, #4, #20
    sbfiz x4, x0, #4, #20
    uxtb w5, w0
    sxtb x6, w0
    sxth x7, w0
    ret

// Data processing, register: add/sub shifted, logical shifted, and the inverted forms.
// compare: x1 x3 x5 x6 x7
case_dpreg_arith:
    add x1, x0, x2, lsl #3
    sub x3, x1, x4, lsr #2
    orr x5, x0, x2, asr #1
    eor x6, x5, x2, lsl #7
    bic x7, x6, x2
    ret

// The 32-bit half of the shifted-register add and subtract, and `neg w` (docs/DECISIONS.md entry 922). The operands carry
// out of bit 31 and x1's upper half is set, so a form that added at 64 bits, or that read the upper half of an input,
// lands on a different number and a different C: `adds w0, w1, w2` is 0xffffffff + 1 at 32 bits, which is 0 with C and Z
// set, and the same add at 64 bits is 0x8000000000000000 with neither. Each flag-setting form is read where it ran, because
// the next one would overwrite nzcv, and the last form sets no flags, so the case's own nzcv is `neg`'s.
// compare: x0 x1 x2 x3 x4 x5 x6
case_dpreg_arith32:
    movz x1, #0xffff
    movk x1, #0xffff, lsl #16
    movk x1, #0xffff, lsl #32
    movk x1, #0x7fff, lsl #48
    movz x2, #1
    adds w0, w1, w2
    mrs x4, nzcv
    subs w3, w1, w2
    mrs x5, nzcv
    neg w6, w2
    add w2, w1, w2
    ret

// Conditional select in all four forms, and the CSET/CINC aliases.
// compare: x1 x3 x4 x5 x6 x7
case_dpreg_cond:
    cmp x0, x2
    csel x1, x0, x2, gt
    csinc x3, x2, x0, eq
    cset x4, ne
    csneg x5, x0, x2, lt
    csinv x6, x0, x2, ge
    cinc x7, x0, mi
    ret

// Multiply and divide, including the accumulate forms and the sign of SDIV.
// compare: x1 x3 x5 x6 x7
case_dpreg_muldiv:
    mul x1, x0, x2
    madd x3, x0, x2, x4
    msub x5, x0, x2, x4
    udiv x6, x0, x2
    sdiv x7, x0, x2
    ret

// Multiply-add and multiply-subtract, long: the two operands are the low 32 bits of their registers and are
// widened either as unsigned or as signed, which is the whole difference between the UM* and SM* forms. The
// operands here are negative as 32-bit values, so a signed form run as unsigned gives a different answer.
// compare: x1 x2 x3 x4 x5 x6 x7
case_dpreg_longmul:
    mov w1, w0
    neg w2, w1
    umaddl x3, w1, w2, x0
    smaddl x4, w1, w2, x0
    umsubl x5, w1, w2, x0
    smsubl x6, w1, w2, x0
    smaddl x7, w2, w2, xzr
    ret

// The modified immediate into vector lanes, in the forms that are not a plain complement: cmode 1110 with op 1
// shifts the byte by eight and does not complement it, which is the form the unwinder uses to write
// 0x00ff000000ff00 into its CIE info (docs/DECISIONS.md entry 215).
// compare: none
case_fp_movi:
    movi d1, #0x00ff000000ff00
    movi v2.16b, #0x5a
    mvni v3.8h, #0x5a, lsl #8
    movi v4.4s, #0x5a, lsl #8
    mvni v5.4s, #0x5a, lsl #8
    movi v6.8h, #0x5a
    fmov d7, d1
    ret

// The 16-byte SIMD load and store with a register offset, which is how the unwinder writes a saved vector:
// `str q0, [x10, w27, uxtw #4]` in its own prologue (docs/DECISIONS.md entry 216).
// compare: x0 x1 x2 x3 x4 x5
case_fp_regoffset:
    adr x9, scratch
    add x9, x9, #128
    mov x10, #0x2222
    str x10, [x9]
    str x10, [x9, #8]
    ldr q0, [x9]
    mov w2, #2
    str q0, [x9, w2, uxtw #4]
    ldr q1, [x9, w2, uxtw #4]
    fmov x0, d1
    mov x3, #3
    str q1, [x9, x3, lsl #4]
    ldr q2, [x9, x3, lsl #4]
    fmov x1, d2
    ldr x4, [x9, #32]
    ldr x5, [x9, #48]
    ret

// The four rounding modes on a double add that is inexact, and the status register after each: FPCR.RMode 00 is
// nearest even, 01 toward +infinity, 10 toward -infinity and 11 toward zero. 1.0 + 2^-60 rounds to 1.0 in every
// mode but toward +infinity, where it is the next double above (docs/DECISIONS.md entry 218).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round:
    adr x9, scratch
    add x9, x9, #192
    movz x10, #0x0000
    movk x10, #0x3ff0, lsl #48
    str x10, [x9]
    movz x10, #0x0000
    movk x10, #0x3c30, lsl #48
    str x10, [x9, #8]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    msr fpsr, xzr
    msr fpcr, xzr
    fadd d2, d0, d1
    fmov x0, d2
    mrs x1, fpsr
    mov x10, #0x00c00000
    msr fpcr, x10
    fadd d3, d0, d1
    fmov x2, d3
    mrs x3, fpsr
    mov x10, #0x00400000
    msr fpcr, x10
    fadd d4, d0, d1
    fmov x4, d4
    mrs x5, fpsr
    mov x10, #0x00800000
    msr fpcr, x10
    fadd d5, d0, d1
    fmov x6, d5
    mrs x7, fpsr
    msr fpcr, xzr
    ret

// Overflow under the directed modes: a finite sum past the largest double. Nearest gives the infinity and sets
// both overflow and inexact; round toward zero gives the largest finite value of the sign; round toward the
// overflowed direction gives the infinity and round away from it gives the finite value (entry 219).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_ovf:
    adr x9, scratch
    add x9, x9, #64
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0x7fef, lsl #48
    str x10, [x9]
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0xffef, lsl #48
    str x10, [x9, #8]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    msr fpcr, xzr
    msr fpsr, xzr
    fadd d2, d0, d0
    fmov x0, d2
    mrs x1, fpsr
    mov x10, #0x00c00000
    msr fpcr, x10
    msr fpsr, xzr
    fadd d3, d0, d0
    fmov x2, d3
    mrs x3, fpsr
    mov x10, #0x00400000
    msr fpcr, x10
    msr fpsr, xzr
    fadd d4, d0, d0
    fmov x4, d4
    mrs x5, fpsr
    mov x10, #0x00800000
    msr fpcr, x10
    msr fpsr, xzr
    fadd d5, d1, d1
    fmov x6, d5
    mrs x7, fpsr
    msr fpcr, xzr
    ret

// Cancellation and the sign of a zero result: an exact sum of opposite values is +0 in every mode but round toward
// negative infinity, where the architecture gives -0 for a sum that cancels to nothing (entry 219).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_zero:
    adr x9, scratch
    add x9, x9, #64
    movz x10, #0x0000
    movk x10, #0x3ff0, lsl #48
    str x10, [x9]
    movz x10, #0x0000
    movk x10, #0xbff0, lsl #48
    str x10, [x9, #8]
    movz x10, #0x0000
    movk x10, #0x8000, lsl #48
    str x10, [x9, #16]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    ldr d2, [x9, #16]
    msr fpcr, xzr
    msr fpsr, xzr
    fadd d3, d0, d1
    fmov x0, d3
    fadd d4, d2, d2
    fmov x1, d4
    mrs x2, fpsr
    mov x10, #0x00800000
    msr fpcr, x10
    msr fpsr, xzr
    fadd d5, d0, d1
    fmov x3, d5
    fadd d6, d2, d2
    fmov x4, d6
    mrs x5, fpsr
    msr fpcr, xzr
    mov x10, #0x0010000000000000
    fmov d7, x10
    fsub d16, d0, d0
    fmov x6, d16
    fadd d17, d7, d7
    fmov x7, d17
    ret

// The subnormal boundary: the smallest normal double plus the smallest subnormal, in the modes that round it
// differently, and two subnormals that add exactly. Addition and subtraction cannot produce an inexact subnormal,
// so the underflow flag is unreachable here and the status words say so (entry 219).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_denorm:
    adr x9, scratch
    add x9, x9, #64
    movz x10, #0x0000
    movk x10, #0x0010, lsl #48
    str x10, [x9]
    movz x10, #0x0001
    str x10, [x9, #8]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    msr fpcr, xzr
    msr fpsr, xzr
    fadd d2, d0, d1
    fmov x0, d2
    mrs x1, fpsr
    mov x10, #0x00400000
    msr fpcr, x10
    msr fpsr, xzr
    fadd d3, d0, d1
    fmov x2, d3
    mrs x3, fpsr
    msr fpcr, xzr
    msr fpsr, xzr
    fadd d4, d1, d1
    fmov x4, d4
    mrs x5, fpsr
    fadd d5, d0, d0
    fmov x6, d5
    mrs x7, fpsr
    ret

// Insert against shift: SRI and SLI keep the destination's own bits on one side and take the shifted source on
// the other, while USHR on the same input and the same amount leaves zeros where the insert leaves the
// destination. The control lanes are the USHR pair: a decoder that treated SRI as a shift would match the control
// and not the oracle (docs/DECISIONS.md entry 220).
// compare: x0 x1 x2 x3 x4
case_simd_sri:
    adr x9, scratch
    add x9, x9, #96
    ldr x10, =0x123456789abcdef0
    str x10, [x9]
    movz x10, #0x4321
    movk x10, #0x8765, lsl #16
    movk x10, #0xcba9, lsl #32
    movk x10, #0x0fed, lsl #48
    str x10, [x9, #8]
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0xffff, lsl #48
    str x10, [x9, #16]
    str x10, [x9, #24]
    ldr q1, [x9]
    ldr q0, [x9, #16]
    sri v0.16b, v1.16b, #3
    fmov x0, d0
    ldr q2, [x9, #16]
    sri v2.8h, v1.8h, #5
    fmov x1, d2
    ldr q3, [x9, #16]
    sli v3.16b, v1.16b, #3
    fmov x2, d3
    ldr q4, [x9, #16]
    ushr v4.16b, v1.16b, #3
    fmov x3, d4
    ldr q5, [x9, #16]
    ushr v5.8h, v1.8h, #5
    fmov x4, d5
    ret

// The one literal load in the fixtures, and the pool it needs: `.ltorg` emits the pending literal here, inside the
// AA_DATA pair, so the refusals row knows those eight bytes are data and the `ldr` encoding itself stays in the
// instruction set the row measures (docs/DECISIONS.md entry 301). Removing it would leave the encoding path untested.
    AA_DATA b1a_pool
    .ltorg
    AA_DATA_END b1a_pool

// Widening forms: the add and multiply that produce lanes twice as wide, in the low and the high half of the
// source, unsigned and signed, on lanes whose top bit is set so the two readings differ (entry 220).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_widen:
    adr x9, scratch
    add x9, x9, #160
    movz x10, #0x3210
    movk x10, #0x7654, lsl #16
    movk x10, #0xba98, lsl #32
    movk x10, #0xfedc, lsl #48
    str x10, [x9]
    movz x10, #0xcdef
    movk x10, #0x89ab, lsl #16
    movk x10, #0x4567, lsl #32
    movk x10, #0x0123, lsl #48
    str x10, [x9, #8]
    ldr q1, [x9]
    uaddl v2.8h, v1.8b, v1.8b
    fmov x0, d2
    saddl v3.8h, v1.8b, v1.8b
    fmov x1, d3
    uaddl2 v4.8h, v1.16b, v1.16b
    fmov x2, d4
    saddl2 v5.8h, v1.16b, v1.16b
    fmov x3, d5
    umull v6.8h, v1.8b, v1.8b
    fmov x4, d6
    smull v7.8h, v1.8b, v1.8b
    fmov x5, d7
    ushll v8.8h, v1.8b, #1
    fmov x6, d8
    sshll v9.8h, v1.8b, #1
    fmov x7, d9
    ret

// The upper half of the widening shifts: USHLL2 and SSHLL2 take the high half of the source where USHLL and SSHLL
// take the low one, so the same source and the same amount give two different answers and a decoder that ignores
// the Q bit cannot match both. The SHL is the control: it shifts inside the 8-bit lane and widens nothing
// (docs/DECISIONS.md entry 224).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_widen2:
    adr x9, scratch
    add x9, x9, #192
    movz x10, #0xcdef
    movk x10, #0x89ab, lsl #16
    movk x10, #0x4567, lsl #32
    movk x10, #0x0123, lsl #48
    str x10, [x9]
    movz x10, #0x3210
    movk x10, #0x7654, lsl #16
    movk x10, #0xba98, lsl #32
    movk x10, #0xfedc, lsl #48
    str x10, [x9, #8]
    ldr q1, [x9]
    ushll v2.8h, v1.8b, #1
    fmov x0, d2
    ushll2 v3.8h, v1.16b, #1
    fmov x1, d3
    sshll v4.8h, v1.8b, #2
    fmov x2, d4
    sshll2 v5.8h, v1.16b, #2
    fmov x3, d5
    ushll2 v6.4s, v1.8h, #3
    fmov x4, d6
    mov x5, v6.d[1]
    sshll2 v7.4s, v1.8h, #3
    fmov x6, d7
    mov x7, v7.d[1]
    ret

// The control for the widening shifts: the same source and amount through SHL, which shifts inside the 8-bit lane
// and widens nothing, against USHLL and SSHLL, which widen and keep the bits SHL drops (entry 224).
// compare: x0 x1 x2 x3
case_simd_widen3:
    adr x9, scratch
    add x9, x9, #192
    movz x10, #0xcdef
    movk x10, #0x89ab, lsl #16
    movk x10, #0x4567, lsl #32
    movk x10, #0x0123, lsl #48
    str x10, [x9]
    movz x10, #0x3210
    movk x10, #0x7654, lsl #16
    movk x10, #0xba98, lsl #32
    movk x10, #0xfedc, lsl #48
    str x10, [x9, #8]
    ldr q1, [x9]
    shl v2.8b, v1.8b, #1
    fmov x0, d2
    ushll v3.8h, v1.8b, #1
    fmov x1, d3
    sshll v4.8h, v1.8b, #1
    fmov x2, d4
    shl v5.16b, v1.16b, #1
    fmov x3, d5
    ret

// Divide by zero against the invalid operations: the two flags a divide can set, and results that tell them apart.
// 1.0/0.0 is an infinity with divide-by-zero, 0.0/0.0 is the default NaN with invalid operation, and infinity over
// infinity is the default NaN as well (docs/DECISIONS.md entry 225).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_fpsr_div:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x0000
    movk x10, #0x3ff0, lsl #48
    str x10, [x9]
    movz x10, #0x0000
    movk x10, #0xbff0, lsl #48
    str x10, [x9, #8]
    movz x10, #0x0000
    movk x10, #0x7ff0, lsl #48
    str x10, [x9, #16]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    ldr d2, [x9, #16]
    fmov d7, xzr
    msr fpsr, xzr
    fdiv d3, d0, d7
    fmov x0, d3
    mrs x1, fpsr
    msr fpsr, xzr
    fdiv d4, d1, d7
    fmov x2, d4
    mrs x3, fpsr
    msr fpsr, xzr
    fdiv d5, d7, d7
    fmov x4, d5
    mrs x5, fpsr
    msr fpsr, xzr
    fdiv d6, d2, d2
    fmov x6, d6
    mrs x7, fpsr
    ret

// The invalid operations that are not a divide, and a valid one beside them: infinity minus infinity is the default
// NaN with invalid operation, while a finite multiply sets nothing (entry 225).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_fpsr_invalid:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x0000
    movk x10, #0x7ff0, lsl #48
    str x10, [x9]
    movz x10, #0x0000
    movk x10, #0xfff0, lsl #48
    str x10, [x9, #8]
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    str x10, [x9, #16]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    ldr d2, [x9, #16]
    msr fpsr, xzr
    fsub d3, d0, d0
    fmov x0, d3
    mrs x1, fpsr
    msr fpsr, xzr
    fadd d4, d0, d1
    fmov x2, d4
    mrs x3, fpsr
    msr fpsr, xzr
    fmul d5, d2, d2
    fmov x4, d5
    mrs x5, fpsr
    msr fpsr, xzr
    fdiv d6, d2, d2
    fmov x6, d6
    mrs x7, fpsr
    ret

// Underflow: a tiny result that is inexact sets underflow and inexact, a tiny result that is exact sets neither, and
// a product that is not tiny sets nothing. The two subnormal results differ only in whether the exact product was
// representable, and the last pair is the control: 2.0 times 2.0 is not tiny and sets nothing
// (docs/DECISIONS.md entry 226).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_uf:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x0001
    str x10, [x9]
    movz x10, #0x0000
    movk x10, #0x3fe0, lsl #48
    str x10, [x9, #8]
    movz x10, #0x0000
    movk x10, #0x3fe8, lsl #48
    str x10, [x9, #16]
    movz x10, #0x0000
    movk x10, #0x0010, lsl #48
    str x10, [x9, #24]
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    str x10, [x9, #32]
    ldr d0, [x9]
    ldr d1, [x9, #8]
    ldr d2, [x9, #16]
    ldr d3, [x9, #24]
    msr fpsr, xzr
    fmul d4, d0, d1
    fmov x0, d4
    mrs x1, fpsr
    msr fpsr, xzr
    fmul d5, d0, d2
    fmov x2, d5
    mrs x3, fpsr
    msr fpsr, xzr
    fmul d6, d3, d1
    fmov x4, d6
    mrs x5, fpsr
    msr fpsr, xzr
    ldr d4, [x9, #32]
    fmul d7, d4, d4
    fmov x6, d7
    mrs x7, fpsr
    ret

// Saturation and the cumulative saturation bit: a lane that clamps sets QC, an exact add does not, and the bit
// stays set through a later exact add until the guest clears FPSR (docs/DECISIONS.md entry 227).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_sat:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0xffff, lsl #48
    str x10, [x9]
    movz x10, #0x0202
    movk x10, #0x0202, lsl #16
    movk x10, #0x0202, lsl #32
    movk x10, #0x0202, lsl #48
    str x10, [x9, #8]
    movz x10, #0x1010
    movk x10, #0x1010, lsl #16
    movk x10, #0x1010, lsl #32
    movk x10, #0x1010, lsl #48
    str x10, [x9, #16]
    ldr q1, [x9]
    ldr q2, [x9, #8]
    ldr q3, [x9, #16]
    msr fpsr, xzr
    uqadd v4.16b, v3.16b, v3.16b
    fmov x0, d4
    mrs x1, fpsr
    uqadd v5.16b, v1.16b, v2.16b
    fmov x2, d5
    mrs x3, fpsr
    uqadd v6.16b, v3.16b, v3.16b
    fmov x4, d6
    mrs x5, fpsr
    msr fpsr, xzr
    mrs x6, fpsr
    sqadd v7.8b, v1.8b, v2.8b
    fmov x7, d7
    ret

// Signed saturation at both ends of the range, at two lane widths, and a vector where only one lane clamps: the
// top clamp is 0x7fff for a halfword and 0x7fffffff for a word, the bottom is 0x8000 and 0x80000000, and QC comes
// up for any of them (docs/DECISIONS.md entry 228).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_sat2:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x7fff
    movk x10, #0x8000, lsl #16
    movk x10, #0x0001, lsl #32
    movk x10, #0xffff, lsl #48
    str x10, [x9]
    movz x10, #0x0001
    movk x10, #0xffff, lsl #16
    movk x10, #0x7fff, lsl #32
    movk x10, #0x0001, lsl #48
    str x10, [x9, #8]
    movz x10, #0xffff
    movk x10, #0x7fff, lsl #16
    movk x10, #0x8000, lsl #48
    str x10, [x9, #16]
    movz x10, #0x0000
    str x10, [x9, #24]
    movz x10, #0x0001
    movk x10, #0xffff, lsl #32
    movk x10, #0xffff, lsl #48
    str x10, [x9, #32]
    str x10, [x9, #40]
    ldr q1, [x9]
    ldr q2, [x9, #8]
    msr fpsr, xzr
    sqadd v3.8h, v1.8h, v2.8h
    fmov x0, d3
    mov x1, v3.d[1]
    mrs x2, fpsr
    ldr q4, [x9, #16]
    ldr q5, [x9, #32]
    msr fpsr, xzr
    sqadd v6.4s, v4.4s, v5.4s
    fmov x3, d6
    mov x4, v6.d[1]
    mrs x5, fpsr
    movz x10, #0x107f
    movk x10, #0x1010, lsl #16
    movk x10, #0x1010, lsl #32
    movk x10, #0x1010, lsl #48
    str x10, [x9, #48]
    movz x10, #0x0001
    str x10, [x9, #56]
    ldr q6, [x9, #48]
    ldr q7, [x9, #56]
    msr fpsr, xzr
    sqadd v8.16b, v6.16b, v7.16b
    fmov x6, d8
    mrs x7, fpsr
    ret

// The permute family: ZIP1 and ZIP2 interleave the low and the high half of both sources, UZP1 and UZP2 keep the
// even or the odd elements, and TRN1 and TRN2 interleave neighbouring pairs. Each pair differs from its partner, so
// a decoder that ignored the opcode field cannot match both (docs/DECISIONS.md entry 229).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_permute:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0xcdef
    movk x10, #0x89ab, lsl #16
    movk x10, #0x4567, lsl #32
    movk x10, #0x0123, lsl #48
    str x10, [x9]
    movz x10, #0x3210
    movk x10, #0x7654, lsl #16
    movk x10, #0xba98, lsl #32
    movk x10, #0xfedc, lsl #48
    str x10, [x9, #8]
    movz x10, #0x7788
    movk x10, #0x5566, lsl #16
    movk x10, #0x3344, lsl #32
    movk x10, #0x1122, lsl #48
    str x10, [x9, #16]
    movz x10, #0xff00
    movk x10, #0xddee, lsl #16
    movk x10, #0xbbcc, lsl #32
    movk x10, #0x99aa, lsl #48
    str x10, [x9, #24]
    ldr q1, [x9]
    ldr q2, [x9, #8]
    zip1 v3.16b, v1.16b, v2.16b
    fmov x0, d3
    mov x1, v3.d[1]
    zip2 v4.16b, v1.16b, v2.16b
    fmov x2, d4
    uzp1 v5.16b, v1.16b, v2.16b
    fmov x3, d5
    uzp2 v6.16b, v1.16b, v2.16b
    fmov x4, d6
    trn1 v7.16b, v1.16b, v2.16b
    fmov x5, d7
    trn2 v8.16b, v1.16b, v2.16b
    fmov x6, d8
    zip1 v9.8h, v1.8h, v2.8h
    fmov x7, d9
    ret

// The 64-bit lanes and the Q=0 arrangements, which the case above cannot report: it fills x0..x7 with the
// 16-byte and halfword results, and the oracle compares eight registers. Same sources, so the two cases differ
// only in the arrangement they ask for (docs/DECISIONS.md entry 229).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_permute2:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0xcdef
    movk x10, #0x89ab, lsl #16
    movk x10, #0x4567, lsl #32
    movk x10, #0x0123, lsl #48
    str x10, [x9]
    movz x10, #0x3210
    movk x10, #0x7654, lsl #16
    movk x10, #0xba98, lsl #32
    movk x10, #0xfedc, lsl #48
    str x10, [x9, #8]
    movz x10, #0x7788
    movk x10, #0x5566, lsl #16
    movk x10, #0x3344, lsl #32
    movk x10, #0x1122, lsl #48
    str x10, [x9, #16]
    movz x10, #0xff00
    movk x10, #0xddee, lsl #16
    movk x10, #0xbbcc, lsl #32
    movk x10, #0x99aa, lsl #48
    str x10, [x9, #24]
    ldr q1, [x9]
    ldr q2, [x9, #8]
    zip1 v3.2d, v1.2d, v2.2d
    fmov x0, d3
    mov x1, v3.d[1]
    zip2 v4.2d, v1.2d, v2.2d
    fmov x2, d4
    mov x3, v4.d[1]
    zip1 v5.8b, v1.8b, v2.8b
    fmov x4, d5
    mov x5, v5.d[1]
    zip1 v6.4h, v1.4h, v2.4h
    fmov x6, d6
    mov x7, v6.d[1]
    ret

// Table lookup and extract. The table is the bytes 0x00 to 0x0f, so a lookup answers with its own index and
// the out-of-range lanes are visible as a difference: TBL writes zero there, TBX leaves the destination byte
// alone, and the destination starts at 0xaa in every byte (docs/DECISIONS.md entry 230).
// compare: x0 x1 x2 x3 x4 x5
case_simd_tbl:
    adr x9, scratch
    add x9, x9, #288
    movz x10, #0x0100
    movk x10, #0x0302, lsl #16
    movk x10, #0x0504, lsl #32
    movk x10, #0x0706, lsl #48
    str x10, [x9]
    movz x10, #0x0908
    movk x10, #0x0b0a, lsl #16
    movk x10, #0x0d0c, lsl #32
    movk x10, #0x0f0e, lsl #48
    str x10, [x9, #8]
    movz x10, #0x0500
    movk x10, #0x100f, lsl #16
    movk x10, #0xff80, lsl #32
    movk x10, #0x0e01, lsl #48
    str x10, [x9, #16]
    movz x10, #0x0220
    movk x10, #0x0403, lsl #16
    movk x10, #0x0706, lsl #32
    movk x10, #0x0908, lsl #48
    str x10, [x9, #24]
    movz x10, #0xaaaa
    movk x10, #0xaaaa, lsl #16
    movk x10, #0xaaaa, lsl #32
    movk x10, #0xaaaa, lsl #48
    str x10, [x9, #32]
    str x10, [x9, #40]
    ldr q1, [x9]
    ldr q2, [x9, #16]
    ldr q3, [x9, #32]
    tbl v4.16b, { v1.16b }, v2.16b
    fmov x0, d4
    mov x1, v4.d[1]
    tbx v3.16b, { v1.16b }, v2.16b
    fmov x2, d3
    mov x3, v3.d[1]
    tbl v5.8b, { v1.16b }, v2.8b
    fmov x4, d5
    mov x5, v5.d[1]
    ret

// Self-modifying code, the half both sides can agree on: a word that has already run once is patched and then
// run again, and the second run executes the new word (docs/DECISIONS.md entry 236). The patch value is data and
// not an instruction the assembler emitted: `mov x2, #3` is 0xd2800062.
//
// The other half, patching the instruction that comes next in the same straight-line block, is measured in the
// entry and not asserted here: this interpreter re-reads the word and answers 2, and the oracle keeps executing
// the block it already translated and answers 1. A row that compares the two cannot carry that case.
// compare: x2 x3
case_smc:
    mov x19, x30
    adr x9, smc_body
    mov x2, #0
    bl  smc_runner
    movz x10, #0x0062
    movk x10, #0xd280, lsl #16
    str w10, [x9]
    bl  smc_runner
    mov x3, x2
    mov x30, x19
    ret

// Multiply under the three directed rounding modes, with two products whose exact values sit at a tie and just
// off one, so the modes disagree: 3.0 * (1 + 2^-52) is exactly halfway between two doubles, and (1 + 2^-52)^2 is
// two ulps and a bit above 1.0. The FPCR is set in the guest, which is what a real program does, and the case
// restores it to zero before it returns (docs/DECISIONS.md entry 240).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_mul:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x0000
    movk x10, #0x4008, lsl #48
    fmov d1, x10
    movz x10, #0x0001
    movk x10, #0x3ff0, lsl #48
    fmov d2, x10
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x0, d0
    fmul d3, d2, d2
    fmov x1, d3
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x2, d0
    fmul d3, d2, d2
    fmov x3, d3
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x4, d0
    fmul d3, d2, d2
    fmov x5, d3
    mov x10, #0
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x6, d0
    fmul d3, d2, d2
    fmov x7, d3
    ret

// The same products on the negative side, where the signed residual and the magnitude disagree: -3.0 * (1+2^-52)
// is between -0x1.8000000000002p1 and -0x1.8000000000001p1, so round-to-nearest takes the even one and the two
// directed modes that face down and toward zero take the other, which is the opposite of what the positive case
// does. The last two registers read FPSR back after an inexact product and after an exact one, so the flags are
// measured and not assumed (docs/DECISIONS.md entry 241).
// compare: x0 x1 x2 x3 x4 x5
case_fp_round_mul_neg:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x0000
    movk x10, #0xc008, lsl #48
    fmov d1, x10
    movz x10, #0x0001
    movk x10, #0x3ff0, lsl #48
    fmov d2, x10
    movz x10, #0x0000
    movk x10, #0x4008, lsl #48
    fmov d4, x10
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    fmov d5, x10
    mov x10, #0
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x3, d0
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul d0, d4, d2
    mrs x4, fpsr
    msr fpsr, xzr
    fmul d0, d4, d5
    mrs x5, fpsr
    ret

// A tiny product under the directed modes. The minimum subnormal times one half is exactly half of the smallest
// representable value, so round-to-nearest ties to even and gives zero while the modes that face up give the
// smallest subnormal; the negative product mirrors it. The last registers read FPSR and multiply the same tiny
// value by one, which is exact and must raise nothing (docs/DECISIONS.md entry 242).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_sub:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0x0001
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x3fe0, lsl #48
    fmov d2, x10
    movz x10, #0x0001
    movk x10, #0x8000, lsl #48
    fmov d4, x10
    movz x10, #0x0000
    movk x10, #0x3ff0, lsl #48
    fmov d5, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul d0, d1, d2
    fmov x0, d0
    mrs x4, fpsr
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x3, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d4, d2
    fmov x5, d0
    mov x10, #0
    msr fpcr, x10
    fmul d0, d4, d2
    fmov x6, d0
    msr fpsr, xzr
    fmul d0, d1, d5
    fmov x7, d0
    ret

// Overflow under the directed modes. The largest finite double times two is beyond the range, so round-to-nearest
// gives an infinity and the mode that faces the other way gives the largest finite value; the negative product
// mirrors it. FPSR is read once, because overflow and inexact are set in every mode here
// (docs/DECISIONS.md entry 243).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_overflow:
    adr x9, scratch
    add x9, x9, #224
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0x7fef, lsl #48
    fmov d1, x10
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0xffef, lsl #48
    fmov d4, x10
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    fmov d2, x10
    mov x10, #0
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x3, d0
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d4, d2
    fmov x4, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d4, d2
    fmov x5, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d4, d2
    fmov x6, d0
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul d0, d1, d2
    mrs x7, fpsr
    ret

// Divide under each rounding mode: an inexact quotient, positive and negative, so the mode that faces the
// result's own direction and the one that faces zero are both visible, and the sign of the dividend alone
// separates the negative ones (docs/DECISIONS.md entry 244).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_div:
    movz x10, #0x0000
    movk x10, #0x3ff0, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x4008, lsl #48
    fmov d2, x10
    movz x10, #0x0000
    movk x10, #0xbff0, lsl #48
    fmov d4, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x3, d0
    mov x10, #0
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x4, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x5, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x6, d0
    mrs x7, fpsr
    ret

// The exact control: six over two is representable, so every mode gives the same value and no flag is set,
// which is what tells a directed mode's step apart from a mode that always steps (docs/DECISIONS.md entry
// 244).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_div_exact:
    movz x10, #0x0000
    movk x10, #0x4018, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    fmov d2, x10
    movz x10, #0x0000
    movk x10, #0xc018, lsl #48
    fmov d4, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x3, d0
    mov x10, #0
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x6, d0
    mrs x7, fpsr
    ret

// A finite quotient beyond the range: every mode overflows, and the mode decides between the infinity and the
// largest finite value of the same sign (docs/DECISIONS.md entry 244).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_div_overflow:
    movz x10, #0xc8a0
    movk x10, #0x85eb, lsl #16
    movk x10, #0xccf3, lsl #32
    movk x10, #0x7fe1, lsl #48
    fmov d1, x10
    movz x10, #0xe8d2
    movk x10, #0x7819, lsl #16
    movk x10, #0x30d6, lsl #32
    movk x10, #0x0007, lsl #48
    fmov d2, x10
    movz x10, #0xc8a0
    movk x10, #0x85eb, lsl #16
    movk x10, #0xccf3, lsl #32
    movk x10, #0xffe1, lsl #48
    fmov d4, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x3, d0
    mov x10, #0
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x6, d0
    mrs x7, fpsr
    ret

// A tiny quotient: subnormal and inexact in every mode, one that rounds to zero and moves to the smallest
// subnormal only toward positive infinity, and a negative subnormal that separates toward negative infinity
// from toward zero (docs/DECISIONS.md entry 244).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_div_tiny:
    movz x10, #0xf359
    movk x10, #0xc2f8, lsl #16
    movk x10, #0x6e1f, lsl #32
    movk x10, #0x01a5, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x2000, lsl #16
    movk x10, #0xa05f, lsl #32
    movk x10, #0x4202, lsl #48
    fmov d2, x10
    movz x10, #0xf359
    movk x10, #0xc2f8, lsl #16
    movk x10, #0x6e1f, lsl #32
    movk x10, #0x81a5, lsl #48
    fmov d4, x10
    movz x10, #0x07e8
    fmov d5, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x3, d0
    mov x10, #0
    msr fpcr, x10
    fdiv d0, d5, d2
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d5, d2
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d4, d2
    fmov x6, d0
    mrs x7, fpsr
    ret

// Single-precision divide under each mode: the inexact quotient, positive and negative, where the mode that
// faces the result and the one that faces zero differ, and the sign of the dividend alone decides which
// (docs/DECISIONS.md entry 245).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_div:
    movz x10, #0x0000
    movk x10, #0x3f80, lsl #16
    fmov s1, w10
    movz x10, #0x0000
    movk x10, #0x4040, lsl #16
    fmov s2, w10
    movz x10, #0x0000
    movk x10, #0xbf80, lsl #16
    fmov s4, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w6, s0
    mrs x7, fpsr
    ret

// The exact control in single precision: six over two is representable, so every mode gives the same value and
// no flag is set (docs/DECISIONS.md entry 245).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_div_exact:
    movz x10, #0x0000
    movk x10, #0x40c0, lsl #16
    fmov s1, w10
    movz x10, #0x0000
    movk x10, #0x4000, lsl #16
    fmov s2, w10
    movz x10, #0x0000
    movk x10, #0xc0c0, lsl #16
    fmov s4, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w6, s0
    mrs x7, fpsr
    ret

// A single-precision quotient beyond the range: every mode overflows, and the mode decides between the
// infinity and the largest finite value of the same sign (docs/DECISIONS.md entry 245).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_div_overflow:
    movz x10, #0xb1e6
    movk x10, #0x7f61, lsl #16
    fmov s1, w10
    movz x10, #0x4260
    movk x10, #0x0da2, lsl #16
    fmov s2, w10
    movz x10, #0xb1e6
    movk x10, #0xff61, lsl #16
    fmov s4, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w6, s0
    mrs x7, fpsr
    ret

// A single-precision quotient below the smallest normal: subnormal and inexact in every mode, where the
// negative one separates toward negative infinity from toward zero (docs/DECISIONS.md entry 245).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_div_tiny:
    movz x10, #0x4260
    movk x10, #0x0da2, lsl #16
    fmov s1, w10
    movz x10, #0x02f9
    movk x10, #0x5015, lsl #16
    fmov s2, w10
    movz x10, #0x4260
    movk x10, #0x8da2, lsl #16
    fmov s4, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w4, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w5, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv s0, s4, s2
    fmov w6, s0
    mrs x7, fpsr
    ret

// Single-precision multiply: an inexact product that rounds up under toward positive infinity, then a product
// beyond the range, so FPSR is read once at the end and carries both flags by then (docs/DECISIONS.md entry
// 245).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_mul:
    movz x10, #0x0001
    movk x10, #0x3f80, lsl #16
    fmov s1, w10
    movz x10, #0xb1e6
    movk x10, #0x7f61, lsl #16
    fmov s4, w10
    movz x10, #0x0000
    movk x10, #0x4120, lsl #16
    fmov s5, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul s0, s1, s1
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fmul s0, s1, s1
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fmul s0, s1, s1
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul s0, s1, s1
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fmul s0, s4, s5
    fmov w4, s0
    mov x10, #0x800000
    msr fpcr, x10
    fmul s0, s4, s5
    fmov w5, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul s0, s4, s5
    fmov w6, s0
    mrs x7, fpsr
    ret

// Single-precision add: one and a ten-millionth, which rounds up under toward positive infinity, then a sum
// beyond the range in the modes that can reach a finite value (docs/DECISIONS.md entry 245).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_add:
    movz x10, #0x0000
    movk x10, #0x3f80, lsl #16
    fmov s1, w10
    movz x10, #0xcc77
    movk x10, #0x322b, lsl #16
    fmov s2, w10
    movz x10, #0xb1e6
    movk x10, #0x7f61, lsl #16
    fmov s4, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fadd s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fadd s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fadd s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fadd s0, s1, s2
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fadd s0, s4, s4
    fmov w4, s0
    mov x10, #0x800000
    msr fpcr, x10
    fadd s0, s4, s4
    fmov w5, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fadd s0, s4, s4
    fmov w6, s0
    mrs x7, fpsr
    ret

// Square root under each mode, and the exact control: the root of two is irrational, so the mode that faces
// it and the one that faces zero differ, and the root of four is exact in every mode with no flag
// (docs/DECISIONS.md entry 246).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_sqrt:
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x4010, lsl #48
    fmov d3, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fsqrt d0, d1
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fsqrt d0, d1
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fsqrt d0, d1
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fsqrt d0, d1
    fmov x3, d0
    mov x10, #0x0
    msr fpcr, x10
    fsqrt d0, d3
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    fsqrt d0, d3
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    fsqrt d0, d3
    fmov x6, d0
    mrs x7, fpsr
    ret

// The same at single width, where the nearest root of two rounds down and it is the mode that faces it that
// steps (docs/DECISIONS.md entry 246).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_sqrt:
    movz x10, #0x0000
    movk x10, #0x4000, lsl #16
    fmov s1, w10
    movz x10, #0x0000
    movk x10, #0x4080, lsl #16
    fmov s3, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fsqrt s0, s1
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fsqrt s0, s1
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fsqrt s0, s1
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fsqrt s0, s1
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fsqrt s0, s3
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    fsqrt s0, s3
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    fsqrt s0, s3
    fmov w6, s0
    mrs x7, fpsr
    ret

// A product exactly at the midpoint between the largest subnormal and the smallest normal, then one that is
// exactly the largest subnormal: tininess is decided before rounding, so the first sets underflow in every
// mode even where it rounds up to the smallest normal, and the second sets nothing (docs/DECISIONS.md entry
// 246).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_underflow_boundary:
    movz x10, #0x0000
    movk x10, #0x0010, lsl #48
    fmov d1, x10
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0x3fef, lsl #48
    fmov d2, x10
    movz x10, #0xfffe
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0x3fef, lsl #48
    fmov d3, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x3, d0
    mov x10, #0x0
    msr fpcr, x10
    fmul d0, d1, d3
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d3
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d3
    fmov x6, d0
    mrs x7, fpsr
    ret

// The single-precision midpoint, where the nearest value rounds up to the smallest normal and the mode toward
// zero takes the largest subnormal, then the exact product one ulp below it (docs/DECISIONS.md entry 246).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp32_round_underflow_boundary:
    movz x10, #0x0000
    movk x10, #0x0080, lsl #16
    fmov s1, w10
    movz x10, #0xffff
    movk x10, #0x3f7f, lsl #16
    fmov s2, w10
    movz x10, #0xfffe
    movk x10, #0x3f7f, lsl #16
    fmov s3, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fmul s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fmul s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul s0, s1, s2
    fmov w3, s0
    mov x10, #0x0
    msr fpcr, x10
    fmul s0, s1, s3
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    fmul s0, s1, s3
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    fmul s0, s1, s3
    fmov w6, s0
    mrs x7, fpsr
    ret

// One ulp past the largest finite value at both widths: the product is beyond the range in every mode, and
// the mode decides between the infinity and the largest finite value (docs/DECISIONS.md entry 246).
// compare: x0 x1 x2 x3 x7
case_fp_round_overflow_boundary:
    movz x10, #0xffff
    movk x10, #0xffff, lsl #16
    movk x10, #0xffff, lsl #32
    movk x10, #0x7fef, lsl #48
    fmov d1, x10
    movz x10, #0x0001
    movk x10, #0x3ff0, lsl #48
    fmov d2, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul d0, d1, d2
    fmov x3, d0
    mrs x7, fpsr
    ret

// A negative quotient that rounds to zero: toward positive infinity the oracle keeps the negative zero, and
// toward negative infinity it takes the smallest negative subnormal, at both widths (docs/DECISIONS.md entry
// 246).
// compare: x0 x1 x2 x3 x7
case_fp_round_negative_zero:
    movz x10, #0x07e8
    movk x10, #0x8000, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x2000, lsl #16
    movk x10, #0xa05f, lsl #32
    movk x10, #0x4202, lsl #48
    fmov d2, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x3, d0
    mrs x7, fpsr
    ret

// A signed integer to floating point under each mode: two to the fifty-three plus one is the first integer a
// double cannot hold, and two to the twenty-four plus one the first a single cannot, so the mode decides the
// step and the inexact flag is set (docs/DECISIONS.md entry 247).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_scvtf:
    movz x9, #0x0001
    movk x9, #0x0020, lsl #48
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    scvtf d0, x9
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    scvtf d0, x9
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    scvtf d0, x9
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    scvtf d0, x9
    fmov x3, d0
    movz x9, #0x0001
    movk x9, #0x0100, lsl #16
    mov x10, #0
    msr fpcr, x10
    scvtf s0, x9
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    scvtf s0, x9
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    scvtf s0, x9
    fmov w6, s0
    mrs x7, fpsr
    ret

// An unsigned integer to floating point at the top of the range, then the exact control: minus seven in an
// integer register is representable in every mode and sets nothing (docs/DECISIONS.md entry 247).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_ucvtf:
    movz x9, #0x0001
    movk x9, #0x8000, lsl #48
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    ucvtf d0, x9
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    ucvtf d0, x9
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    ucvtf d0, x9
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    ucvtf d0, x9
    fmov x3, d0
    movz x9, #0xfff9
    movk x9, #0xffff, lsl #16
    movk x9, #0xffff, lsl #32
    movk x9, #0xffff, lsl #48
    mov x10, #0
    msr fpcr, x10
    scvtf d0, w9
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    scvtf d0, w9
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    scvtf d0, w9
    fmov x6, d0
    mrs x7, fpsr
    ret

// The single-precision overflow boundary at all four modes: one ulp past the largest finite value is beyond
// the range in every mode, and the mode decides between the infinity and the largest finite value
// (docs/DECISIONS.md entry 247).
// compare: x0 x1 x2 x3 x7
case_fp32_round_overflow_boundary:
    movz x10, #0xffff
    movk x10, #0x7f7f, lsl #16
    fmov s1, w10
    movz x10, #0x0001
    movk x10, #0x3f80, lsl #16
    fmov s2, w10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fmul s0, s1, s2
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    fmul s0, s1, s2
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    fmul s0, s1, s2
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    fmul s0, s1, s2
    fmov w3, s0
    mrs x7, fpsr
    ret

// A positive quotient that rounds to zero: toward positive infinity it takes the smallest positive subnormal,
// and the other three modes keep the positive zero, at both widths (docs/DECISIONS.md entry 247).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_positive_zero:
    movz x10, #0x07e8
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x2000, lsl #16
    movk x10, #0xa05f, lsl #32
    movk x10, #0x4202, lsl #48
    fmov d2, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fdiv d0, d1, d2
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    fdiv d0, d1, d2
    fmov x3, d0
    movz x10, #0x0001
    fmov s1, w10
    movz x10, #0xa05f
    movk x10, #0x4202, lsl #16
    fmov s2, w10
    mov x10, #0
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w4, s0
    mov x10, #0x400000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w5, s0
    mov x10, #0x800000
    msr fpcr, x10
    fdiv s0, s1, s2
    fmov w6, s0
    mrs x7, fpsr
    ret

// The unsigned conversion at the top of the 32-bit range, where the nearest single value rounds up to two to
// the thirty-two and it is the modes that face zero that step down, the mirror of the 2^53+1 double case
// (docs/DECISIONS.md entry 250).
// compare: x0 x1 x2 x3 x7
case_fp32_round_ucvtf_max:
    movz x9, #0xffff
    movk x9, #0xffff, lsl #16
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    ucvtf s0, w9
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    ucvtf s0, w9
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    ucvtf s0, w9
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    ucvtf s0, w9
    fmov w3, s0
    mrs x7, fpsr
    ret

// A conversion that is inexact and out of range at once, and the control that shows the mode does not move
// it: one to the thirtieth saturates to the largest signed integer with the invalid flag in all four modes,
// and two and a half truncates to two in all four (docs/DECISIONS.md entry 250).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_fcvtzs_range:
    movz x10, #0x8cea
    movk x10, #0x39a0, lsl #16
    movk x10, #0x3e59, lsl #32
    movk x10, #0x4629, lsl #48
    fmov d1, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fcvtzs x8, d1
    mov x0, x8
    mov x10, #0x400000
    msr fpcr, x10
    fcvtzs x8, d1
    mov x1, x8
    mov x10, #0x800000
    msr fpcr, x10
    fcvtzs x8, d1
    mov x2, x8
    mov x10, #0xc00000
    msr fpcr, x10
    fcvtzs x8, d1
    mov x3, x8
    movz x10, #0x0000
    movk x10, #0x4004, lsl #48
    fmov d1, x10
    mov x10, #0
    msr fpcr, x10
    fcvtzs x8, d1
    mov x4, x8
    mov x10, #0x400000
    msr fpcr, x10
    fcvtzs x8, d1
    mov x5, x8
    mov x10, #0x800000
    msr fpcr, x10
    fcvtzs x8, d1
    mov x6, x8
    mrs x7, fpsr
    ret

// The fixed-point form with fbits eight on an integer whose shifted result is inexact, with the plain form on
// the same integer as the separator: the two words differ in the fbits field alone, so a reading that
// ignored the field could not produce both answers (docs/DECISIONS.md entry 250).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_scvtf_fbits:
    movz x9, #0xfff9
    movk x9, #0xffff, lsl #16
    movk x9, #0xffff, lsl #32
    movk x9, #0x7fff, lsl #48
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    scvtf d0, x9, #8
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    scvtf d0, x9, #8
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    scvtf d0, x9, #8
    fmov x2, d0
    mov x10, #0xc00000
    msr fpcr, x10
    scvtf d0, x9, #8
    fmov x3, d0
    mov x10, #0
    msr fpcr, x10
    scvtf d0, x9
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    scvtf d0, x9
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    scvtf d0, x9
    fmov x6, d0
    mrs x7, fpsr
    ret

// The unsigned conversion's two flags and a NaN through the signed one: one to the thirtieth is beyond the
// range, a negative value is invalid for an unsigned result, two and a half is inexact, and a NaN is invalid
// with a zero result (docs/DECISIONS.md entry 252).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_fcvtzu_flags:
    movz x10, #0x8cea
    movk x10, #0x39a0, lsl #16
    movk x10, #0x3e59, lsl #32
    movk x10, #0x4629, lsl #48
    fmov d1, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fcvtzu x8, d1
    mov x0, x8
    movz x10, #0x0000
    movk x10, #0xbff0, lsl #48
    fmov d1, x10
    fcvtzu x8, d1
    mov x1, x8
    movz x10, #0x0000
    movk x10, #0x4004, lsl #48
    fmov d1, x10
    fcvtzu x8, d1
    mov x2, x8
    movz x10, #0x0000
    movk x10, #0x7ff8, lsl #48
    fmov d1, x10
    fcvtzs x8, d1
    mov x3, x8
    movz x10, #0x8cea
    movk x10, #0x39a0, lsl #16
    movk x10, #0x3e59, lsl #32
    movk x10, #0x4629, lsl #48
    fmov d1, x10
    mov x10, #0x400000
    msr fpcr, x10
    fcvtzu x8, d1
    mov x4, x8
    mov x10, #0x800000
    msr fpcr, x10
    fcvtzu x8, d1
    mov x5, x8
    mov x10, #0xc00000
    msr fpcr, x10
    fcvtzu x8, d1
    mov x6, x8
    mrs x7, fpsr
    ret

// The single-precision fixed-point conversion: the integer shifted right by four is inexact at single width,
// so the modes that face zero step down and the ones that face the value do not (docs/DECISIONS.md entry
// 252).
// compare: x0 x1 x2 x3 x7
case_fp32_round_scvtf_fbits:
    movz x9, #0xfff9
    movk x9, #0x7fff, lsl #16
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    scvtf s0, w9, #4
    fmov w0, s0
    mov x10, #0x400000
    msr fpcr, x10
    scvtf s0, w9, #4
    fmov w1, s0
    mov x10, #0x800000
    msr fpcr, x10
    scvtf s0, w9, #4
    fmov w2, s0
    mov x10, #0xc00000
    msr fpcr, x10
    scvtf s0, w9, #4
    fmov w3, s0
    mrs x7, fpsr
    ret

// The fixed-point conversions to an integer: the value times sixteen truncated, exact in the first four, then
// an inexact single, one beyond the 32-bit range and a negative double, so the flags read at the end carry both
// (docs/DECISIONS.md entry 253).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_fcvt_int_fbits:
    movz x10, #0x0000
    movk x10, #0x8000, lsl #32
    movk x10, #0x4035, lsl #48
    fmov d1, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    fcvtzs x8, d1, #4
    mov x0, x8
    mov x10, #0x400000
    msr fpcr, x10
    fcvtzs x8, d1, #4
    mov x1, x8
    mov x10, #0x800000
    msr fpcr, x10
    fcvtzs x8, d1, #4
    mov x2, x8
    mov x10, #0xc00000
    msr fpcr, x10
    fcvtzs x8, d1, #4
    mov x3, x8
    movz x10, #0x001a
    movk x10, #0x41ac, lsl #16
    fmov s1, w10
    mov x10, #0
    msr fpcr, x10
    fcvtzu w8, s1, #4
    mov x4, x8
    movz x10, #0xf2ca
    movk x10, #0x7149, lsl #16
    fmov s1, w10
    fcvtzu w8, s1, #4
    mov x5, x8
    movz x10, #0x0000
    movk x10, #0x8000, lsl #32
    movk x10, #0xc035, lsl #48
    fmov d1, x10
    fcvtzs x8, d1, #4
    mov x6, x8
    mrs x7, fpsr
    ret

// The rounding forms that carry their own rule, and the exact control: a half-integer through FRINTN, FRINTP,
// FRINTM, FRINTZ, FRINTA and FRINTI rounds six ways and sets no flag, which is what separates them from FRINTX
// (docs/DECISIONS.md entry 255).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_frint:
    movz x10, #0x0000
    movk x10, #0x4004, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0xc004, lsl #48
    fmov d2, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    frintn d0, d1
    fmov x0, d0
    frintp d0, d1
    fmov x1, d0
    frintm d0, d2
    fmov x2, d0
    frintz d0, d2
    fmov x3, d0
    frinta d0, d1
    fmov x4, d0
    mov x10, #0x400000
    msr fpcr, x10
    frinti d0, d1
    fmov x5, d0
    mov x10, #0x800000
    msr fpcr, x10
    frinti d0, d2
    fmov x6, d0
    mrs x7, fpsr
    ret

// FRINTX on the same half-integer at three modes and on a whole number as the exact control: it is the one
// of the family that sets inexact, and only when the value is not already integral (docs/DECISIONS.md entry
// 255).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_frintx:
    movz x10, #0x0000
    movk x10, #0x4004, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0x4000, lsl #48
    fmov d2, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    frintx d0, d1
    fmov x0, d0
    mov x10, #0x400000
    msr fpcr, x10
    frintx d0, d1
    fmov x1, d0
    mov x10, #0x800000
    msr fpcr, x10
    frintx d0, d1
    fmov x2, d0
    mrs x3, fpsr
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    frintx d0, d2
    fmov x4, d0
    mrs x5, fpsr
    mov x6, x5
    mrs x7, fpsr
    ret

// The family's edges: an infinity, a negative infinity and a quiet NaN through FRINTN, the single-precision
// forms on a half-integer, and a quarter below zero through FRINTP, which lands on a negative zero
// (docs/DECISIONS.md entry 256).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_fp_round_frint_edge:
    movz x10, #0x0000
    movk x10, #0x7ff0, lsl #48
    fmov d1, x10
    movz x10, #0x0000
    movk x10, #0xfff0, lsl #48
    fmov d2, x10
    movz x10, #0x0000
    movk x10, #0x7ff8, lsl #48
    fmov d3, x10
    movz x10, #0x0000
    movk x10, #0x4020, lsl #16
    fmov s4, w10
    movz x10, #0x0000
    movk x10, #0xc020, lsl #16
    fmov s5, w10
    movz x10, #0x0000
    movk x10, #0xbfd0, lsl #48
    fmov d6, x10
    mov x10, #0
    msr fpcr, x10
    msr fpsr, xzr
    frintn d0, d1
    fmov x0, d0
    frintn d0, d2
    fmov x1, d0
    frintn d0, d3
    fmov x2, d0
    frintn s0, s4
    fmov w3, s0
    frintp s0, s4
    fmov w4, s0
    frintm s0, s5
    fmov w5, s0
    frintp d0, d6
    fmov x6, d0
    mrs x7, fpsr
    ret

// One instruction that is patched between the two calls above.
smc_runner:
    b   smc_body
smc_body:
    add x2, x2, #1
    ret

// Extract: the two sources are 0x00 to 0x0f and 0x10 to 0x1f, so every offset that is not zero takes part of
// its window from the second register and the window's own start is visible in the low byte.
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_ext:
    adr x9, scratch
    add x9, x9, #288
    movz x10, #0x0100
    movk x10, #0x0302, lsl #16
    movk x10, #0x0504, lsl #32
    movk x10, #0x0706, lsl #48
    str x10, [x9]
    movz x10, #0x0908
    movk x10, #0x0b0a, lsl #16
    movk x10, #0x0d0c, lsl #32
    movk x10, #0x0f0e, lsl #48
    str x10, [x9, #8]
    movz x10, #0x1110
    movk x10, #0x1312, lsl #16
    movk x10, #0x1514, lsl #32
    movk x10, #0x1716, lsl #48
    str x10, [x9, #16]
    movz x10, #0x1918
    movk x10, #0x1b1a, lsl #16
    movk x10, #0x1d1c, lsl #32
    movk x10, #0x1f1e, lsl #48
    str x10, [x9, #24]
    ldr q1, [x9]
    ldr q2, [x9, #16]
    ext v4.16b, v1.16b, v2.16b, #0
    fmov x0, d4
    mov x1, v4.d[1]
    ext v5.16b, v1.16b, v2.16b, #8
    fmov x2, d5
    mov x3, v5.d[1]
    ext v6.16b, v1.16b, v2.16b, #15
    fmov x4, d6
    mov x5, v6.d[1]
    ext v7.8b, v1.8b, v2.8b, #3
    fmov x6, d7
    mov x7, v7.d[1]
    ret

// Tables of two, three and four registers. The table registers hold the bytes 0x00 to 0x3f in order, so a lookup
// answers with its own index across the register boundaries, and the two index vectors put lanes on both sides
// of every boundary: index A asks for 0x0f and 0x10, 0x1f and 0x20, and one byte past a two-register table;
// index B asks for 0x3f and 0x40, the last byte of a four-register table and the first byte past it
// (docs/DECISIONS.md entry 231).
// compare: x0 x1 x2 x3 x4 x5 x6 x7
case_simd_tbl2:
    adr x9, scratch
    add x9, x9, #352
    movz x10, #0x0100
    movk x10, #0x0302, lsl #16
    movk x10, #0x0504, lsl #32
    movk x10, #0x0706, lsl #48
    str x10, [x9]
    movz x10, #0x0908
    movk x10, #0x0b0a, lsl #16
    movk x10, #0x0d0c, lsl #32
    movk x10, #0x0f0e, lsl #48
    str x10, [x9, #8]
    movz x10, #0x1110
    movk x10, #0x1312, lsl #16
    movk x10, #0x1514, lsl #32
    movk x10, #0x1716, lsl #48
    str x10, [x9, #16]
    movz x10, #0x1918
    movk x10, #0x1b1a, lsl #16
    movk x10, #0x1d1c, lsl #32
    movk x10, #0x1f1e, lsl #48
    str x10, [x9, #24]
    movz x10, #0x2120
    movk x10, #0x2322, lsl #16
    movk x10, #0x2524, lsl #32
    movk x10, #0x2726, lsl #48
    str x10, [x9, #32]
    movz x10, #0x2928
    movk x10, #0x2b2a, lsl #16
    movk x10, #0x2d2c, lsl #32
    movk x10, #0x2f2e, lsl #48
    str x10, [x9, #40]
    movz x10, #0x3130
    movk x10, #0x3332, lsl #16
    movk x10, #0x3534, lsl #32
    movk x10, #0x3736, lsl #48
    str x10, [x9, #48]
    movz x10, #0x3938
    movk x10, #0x3b3a, lsl #16
    movk x10, #0x3d3c, lsl #32
    movk x10, #0x3f3e, lsl #48
    str x10, [x9, #56]
    movz x10, #0x0f00
    movk x10, #0x1f10, lsl #16
    movk x10, #0xff20, lsl #32
    movk x10, #0x1e11, lsl #48
    str x10, [x9, #64]
    str xzr, [x9, #72]
    movz x10, #0x0f00
    movk x10, #0x2010, lsl #16
    movk x10, #0x3f30, lsl #32
    movk x10, #0x3e40, lsl #48
    str x10, [x9, #80]
    str xzr, [x9, #88]
    movz x10, #0xaaaa
    movk x10, #0xaaaa, lsl #16
    movk x10, #0xaaaa, lsl #32
    movk x10, #0xaaaa, lsl #48
    str x10, [x9, #96]
    str x10, [x9, #104]
    ldr q1, [x9]
    ldr q2, [x9, #16]
    ldr q3, [x9, #32]
    ldr q4, [x9, #48]
    ldr q5, [x9, #64]
    ldr q6, [x9, #80]
    ldr q7, [x9, #96]
    tbl v8.16b, { v1.16b, v2.16b }, v5.16b
    fmov x0, d8
    mov x1, v8.d[1]
    tbl v9.16b, { v1.16b, v2.16b, v3.16b }, v5.16b
    fmov x2, d9
    mov x3, v9.d[1]
    tbl v10.16b, { v1.16b, v2.16b, v3.16b, v4.16b }, v6.16b
    fmov x4, d10
    mov x5, v10.d[1]
    tbx v7.16b, { v1.16b, v2.16b, v3.16b, v4.16b }, v6.16b
    fmov x6, d7
    mov x7, v7.d[1]
    ret

// The destination aliasing the table. The first lookup writes the register it is also reading the index from, and
// the second writes the table's own first register; both must answer with what the unaliased case answered,
// because every source is read before the destination is written (docs/DECISIONS.md entry 231).
// compare: x0 x1 x2 x3
case_simd_tbl3:
    adr x9, scratch
    add x9, x9, #352
    movz x10, #0x0100
    movk x10, #0x0302, lsl #16
    movk x10, #0x0504, lsl #32
    movk x10, #0x0706, lsl #48
    str x10, [x9]
    movz x10, #0x0908
    movk x10, #0x0b0a, lsl #16
    movk x10, #0x0d0c, lsl #32
    movk x10, #0x0f0e, lsl #48
    str x10, [x9, #8]
    movz x10, #0x1110
    movk x10, #0x1312, lsl #16
    movk x10, #0x1514, lsl #32
    movk x10, #0x1716, lsl #48
    str x10, [x9, #16]
    movz x10, #0x1918
    movk x10, #0x1b1a, lsl #16
    movk x10, #0x1d1c, lsl #32
    movk x10, #0x1f1e, lsl #48
    str x10, [x9, #24]
    movz x10, #0x2120
    movk x10, #0x2322, lsl #16
    movk x10, #0x2524, lsl #32
    movk x10, #0x2726, lsl #48
    str x10, [x9, #32]
    movz x10, #0x2928
    movk x10, #0x2b2a, lsl #16
    movk x10, #0x2d2c, lsl #32
    movk x10, #0x2f2e, lsl #48
    str x10, [x9, #40]
    movz x10, #0x3130
    movk x10, #0x3332, lsl #16
    movk x10, #0x3534, lsl #32
    movk x10, #0x3736, lsl #48
    str x10, [x9, #48]
    movz x10, #0x3938
    movk x10, #0x3b3a, lsl #16
    movk x10, #0x3d3c, lsl #32
    movk x10, #0x3f3e, lsl #48
    str x10, [x9, #56]
    movz x10, #0x0f00
    movk x10, #0x1f10, lsl #16
    movk x10, #0xff20, lsl #32
    movk x10, #0x1e11, lsl #48
    str x10, [x9, #64]
    str xzr, [x9, #72]
    movz x10, #0x0f00
    movk x10, #0x2010, lsl #16
    movk x10, #0x3f30, lsl #32
    movk x10, #0x3e40, lsl #48
    str x10, [x9, #80]
    str xzr, [x9, #88]
    movz x10, #0xaaaa
    movk x10, #0xaaaa, lsl #16
    movk x10, #0xaaaa, lsl #32
    movk x10, #0xaaaa, lsl #48
    str x10, [x9, #96]
    str x10, [x9, #104]
    ldr q1, [x9]
    ldr q2, [x9, #16]
    ldr q3, [x9, #32]
    ldr q4, [x9, #48]
    ldr q5, [x9, #64]
    ldr q6, [x9, #80]
    ldr q7, [x9, #96]
    tbl v5.16b, { v1.16b, v2.16b }, v5.16b
    fmov x0, d5
    mov x1, v5.d[1]
    tbl v1.16b, { v1.16b, v2.16b }, v5.16b
    fmov x2, d1
    mov x3, v1.d[1]
    ret

// Branches: a counted loop with B.cond, a compare-and-branch, and a test-bit branch.
// compare: x0 x1 x2 x3 x4
case_branch_cond:
    mov x1, #0
    mov x2, #0
1:
    add x1, x1, x2
    add x2, x2, #1
    cmp x2, #10
    b.lt 1b
    cbz x2, 2f
    mov x3, #1
2:
    tbnz x0, #63, 3f
    mov x4, #2
    b 4f
3:
    mov x4, #3
4:
    ret

// Branches: BL and RET, then BR through a register.
// compare: x0 x1 x2
case_branch_call:
    mov x9, x30
    adr x11, 1f
    bl 2f
    br x11
2:
    mov x1, #7
    ret
1:
    mov x2, #9
    mov x0, x1
    ret x9

// Loads and stores, unsigned immediate: the four widths, stored then read back, with the loads that
// zero-extend and the loads that sign-extend.
// compare: x4 x5 x6 x7
case_ldstimm_widths:
    adr x9, scratch
    str x0, [x9, #0]
    str w1, [x9, #8]
    strh w2, [x9, #12]
    strb w3, [x9, #14]
    ldr x4, [x9, #0]
    ldr w5, [x9, #8]
    ldrh w6, [x9, #12]
    ldrb w7, [x9, #14]
    ret

// Loads and stores, pre-index, post-index and a negative signed offset.
// compare: x1 x2 x3
case_ldstimm_index:
    adr x9, scratch
    add x9, x9, #32
    str x0, [x9, #8]!
    ldr x1, [x9], #8
    ldr x2, [x9, #-8]
    mov x3, x9
    ret

// Loads and stores, register offset, with and without the scaled shift.
// compare: x2 x3
case_ldstreg:
    adr x9, scratch
    add x9, x9, #96
    str x0, [x9]
    mov x10, #8
    str x1, [x9, x10]
    ldr x2, [x9, x10]
    ldr x3, [x9, x10, lsl #3]
    ret

// The pair forms, 64-bit and 32-bit.
// compare: x2 x3 x6 x7
case_ldstpair:
    adr x9, scratch
    add x9, x9, #128
    stp x0, x1, [x9]
    ldp x2, x3, [x9]
    stp w4, w5, [x9, #16]
    ldp w6, w7, [x9, #16]
    ret

// A pair of d registers: what the store writes, what the load reads back, and that the bytes on either side of
// the sixteen the pair touches are unchanged. The case is written so the oracle and the interpreter have to agree
// on the bytes in memory, not only on the registers (docs/DECISIONS.md entry 210).
// compare: x0 x1 x2 x3 x4 x5
case_fp_pair_d:
    adr x9, scratch
    add x9, x9, #192
    str x4, [x9, #-8]
    str x5, [x9, #16]
    fmov d0, x2
    fmov d1, x3
    stp d0, d1, [x9]
    ldr x0, [x9, #-8]
    ldr x1, [x9, #16]
    ldp d2, d3, [x9]
    fmov x2, d2
    fmov x3, d3
    ldr x4, [x9]
    ldr x5, [x9, #8]
    ret

// Single s and d register stores and loads, with the bytes on either side checked: what the store wrote, what the
// load read back, and that the neighbours are untouched (docs/DECISIONS.md entry 211).
// compare: x0 x1 x2 x3 x6 x7
case_fp_single_d:
    adr x9, scratch
    add x9, x9, #224
    str x4, [x9, #-8]
    str x5, [x9, #8]
    fmov d0, x2
    str d0, [x9]
    ldr x0, [x9, #-8]
    ldr x1, [x9, #8]
    ldr d1, [x9]
    fmov x2, d1
    ldr x3, [x9]
    fmov s5, w5
    str s5, [x9, #16]
    ldr w6, [x9, #16]
    ldr s2, [x9, #16]
    fmov w7, s2
    ret

// An unaligned q access: the store is at an address three bytes past a sentinel word, so the bytes on either side
// of the sixteen it writes have to be unchanged, and the load has to read back what the store wrote
// (docs/DECISIONS.md entry 212).
// compare: x0 x1 x2 x3 x4 x5
case_fp_unaligned_q:
    adr x9, scratch
    add x9, x9, #128
    mov x10, #0x1111
    str x10, [x9]
    str x10, [x9, #8]
    str x10, [x9, #16]
    str x10, [x9, #24]
    ldr q0, [x9]
    fmov d0, x2
    stur q0, [x9, #3]
    ldur q1, [x9, #3]
    ldr x0, [x9]
    ldr x1, [x9, #16]
    fmov x2, d1
    str q1, [x9, #32]
    ldr x3, [x9, #32]
    ldr x4, [x9, #40]
    mov x5, x10
    ret

// Load from a literal pool.
// compare: x1 x2 x3
case_ldstlit:
    movz x1, #0x7788
    movk x1, #0x5566, lsl #16
    movk x1, #0x3344, lsl #32
    movk x1, #0x1122, lsl #48
    ldr w2, lit32
    ldrsw x3, lit32
    b 1f
lit32:
    AA_DATA b1a_1
    .word 0xdeadbeef
    AA_DATA_END b1a_1
1:
    ret

// Data processing, register: the extended-register forms, with and without sign, and with the shift.
// compare: x1 x3 x4 x6
case_dpreg_extend:
    add x1, x0, w2, uxtb
    sub x3, x0, w2, sxtb #2
    add x4, x0, w5, uxth
    sub x6, x0, w5, sxth #1
    ret

// Conditional compare, both polarities, register and immediate.
// compare: x1 x2
case_dpimm_ccmp:
    cmp x0, x2
    ccmp x0, x2, #0, eq
    mov x1, #1
    ccmn w0, #3, #0xf, ne
    mov x2, #2
    ccmp x0, #7, #6, ge
    ret

// Bitfield insert: BFI and BFXIL keep the destination's bits outside the field.
// compare: x1 x3 x4
case_bitfield_insert:
    mov x1, x0
    bfi x1, x2, #8, #16
    bfxil x3, x0, #4, #8
    mov x4, x0
    bfi w4, w2, #3, #5
    ret

// The stack pointer as a base: ADD/SUB extended with SP, and the immediate form on SP.
// compare: x1 x2
// The stack pointer in the immediate form as the destination and as a source, and in the extended form - which is what
// `mov x2, sp` assembles to. It was called `case_dpreg_sp`, which claimed the register form: the shifted-register group
// reads register 31 as zero and does not carry the stack pointer at all, so no case in it can be about SP (entry 634),
// and the name was wrong about the form this case exercises (docs/DECISIONS.md entry 637).
case_dpimm_sp_ext:
    adr x9, scratch
    add sp, x9, #64
    sub sp, sp, #16
    add x1, sp, #8
    mov x2, sp
    ret

    .align 3
in:
    AA_DATA b1a_2
    .quad 0x0123456789abcdef
    AA_DATA_END b1a_2
    AA_DATA b1a_3
    .quad 0xffffffffffffffff
    AA_DATA_END b1a_3
    AA_DATA b1a_4
    .quad 7
    AA_DATA_END b1a_4
    AA_DATA b1a_5
    .quad 0x8000000000000000
    AA_DATA_END b1a_5
    AA_DATA b1a_6
    .quad 3
    AA_DATA_END b1a_6
    AA_DATA b1a_7
    .quad 0x00000000ffffffff
    AA_DATA_END b1a_7
    AA_DATA b1a_8
    .quad 0x000000007fffffff
    AA_DATA_END b1a_8
    AA_DATA b1a_9
    .quad 0xdeadbeefcafebabe
    AA_DATA_END b1a_9

out:
    AA_DATA b1a_10
    .space 1368
    AA_DATA_END b1a_10

scratch:
    AA_DATA b1a_11
    .space 512
    AA_DATA_END b1a_11

// The data-processing 1-source group: the scalar reverses, the bit reverse and the two counts. Every operand is chosen so
// that a wrong answer differs from the right one in more than one bit, which is what makes a case worth having.
// compare: x1 x2 x3 x5 x6 x7
case_dp1src_rev:
    rev     w1, w0
    rev     x2, x1
    rev16   w3, w0
    rbit    w5, w0
    clz     x6, x0
    cls     w7, w0
    ret

// The stack pointer in an add immediate: register 31 is SP in this group, not XZR, and the translated path refuses the form,
// so the interpreter's handling of SP is the only thing standing between `add sp, sp, #N` and a silently wrong stack. Both
// runners now start SP at the same constant, so this case can assert the absolute value as well as the adjustment: x0 is SP
// after the add, x1 the adjustment, and x2 is zero when the restore put SP back exactly.
// compare: x0 x1 x2
case_dpimm_sp:
    add     sp, sp, #0x30
    mov     x0, sp
    sub     sp, sp, #0x30
    mov     x2, sp
    sub     x1, x0, x2
    ret

// The condition the body actually branches on, and the one the fixture set did not have: the benchmark's three conditional
// branches are all `b.ge`, while the fixture set exercised only `b.lt` and `b.ne` (docs/DECISIONS.md entry 626). A signed
// greater-or-equal is N == V, which is not any single flag, so it is worth its own case rather than being assumed to follow
// from the two the set had. Both outcomes are reported: x1 is set on the taken path, x2 on the fallthrough.
// compare: x1 x2
case_branch_ge:
    mov     x1, #0
    mov     x2, #0
    cmp     x0, x3                // the inputs: x0 against x3
    b.ge    ge_taken
    mov     x2, #1                // not taken: the fallthrough ran
    b       done
ge_taken:
    mov     x1, #1                // taken
done:
    ret
