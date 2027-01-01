// Rung B4 fixture, first slice: scalar floating point in both widths, two sources at a time, and the moves
// that carry a result out to a general register so both runners can compare it bit for bit.
//
// Every case reads its operands from the same eight-word table the other rungs use and returns in x0, so the
// comparison stays the one the harness already makes: eight registers and the flags, from the interpreter and
// from the oracle, diffed line for line.
//
// What this fixture cannot show, and the entry says so: a rounding mode other than nearest-even, because the
// interpreter refuses every other mode at the point of the operation rather than rounding wrongly.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// qNaN + sNaN: the signaling operand is quieted and wins, so the payload has to be the sNaN's.
// compare: x0
case_add_snan:
    fmov d0, x0
    fmov d1, x1
    fadd d2, d0, d1
    fmov x0, d2
    ret

// qNaN + 1.0: the quiet NaN wins and keeps its payload.
// compare: x0
case_add_qnan:
    fmov d0, x0
    fmov d1, x3
    fadd d2, d0, d1
    fmov x0, d2
    ret

// -0.0 + -0.0: the sign survives.
// compare: x0
case_add_negzero:
    fmov d0, x5
    fmov d1, x5
    fadd d2, d0, d1
    fmov x0, d2
    ret

// compare: x0
case_sub:
    fmov d0, x3
    fmov d1, x2
    fsub d2, d0, d1
    fmov x0, d2
    ret

// The smallest denormal times 1.0 stays denormal, which a flush-to-zero implementation would lose.
// compare: x0
case_mul_denorm:
    fmov d0, x4
    fmov d1, x2
    fmul d2, d0, d1
    fmov x0, d2
    ret

// 1.0 / 0.0 is +infinity and not a trap.
// compare: x0
case_div_inf:
    fmov d0, x2
    fmov d1, x5
    fdiv d2, d0, d1
    fmov x0, d2
    ret

// 1.0 / 3.0: the last bit of the quotient is the whole point.
// compare: x0
case_div_third:
    fmov d0, x2
    fmov d1, x3
    fdiv d2, d0, d1
    fmov x0, d2
    ret

// FMAX with a NaN operand returns the other operand.
// compare: x0
case_max_nan:
    fmov d0, x0
    fmov d1, x3
    fmax d2, d0, d1
    fmov x0, d2
    ret

// FMAX with a signalling NaN: the operand is quieted, wins the priority rule, and the invalid bit is raised - the one
// NaN case ARM and the host agree on, which is why the arm keeps the host's bit when a signalling operand was present
// (docs/DECISIONS.md entry 920).
// compare: x0
case_max_snan:
    fmov d0, x1
    fmov d1, x3
    fmax d2, d0, d1
    fmov x0, d2
    ret

// FMAX of two ordinary numbers: nothing is raised, and the larger is the answer. The case that shows the fix does not
// clear a flag it should keep, and does not invent one.
// compare: x0
case_max_plain:
    fmov d0, x2
    fmov d1, x3
    fmax d2, d0, d1
    fmov x0, d2
    ret

// FMAX of two signalling NaNs: the first operand wins the priority rule and the invalid bit is raised once.
// compare: x0
case_max_both_snan:
    fmov d0, x1
    fmov d1, x1
    fmax d2, d0, d1
    fmov x0, d2
    ret

// FMIN of two negative zeros keeps the negative sign.
// compare: x0
case_min_zeros:
    fmov d0, x5
    fmov d1, x5
    fmin d2, d0, d1
    fmov x0, d2
    ret

// Single precision: 1.0f + 3.0f, loaded as words and moved into the lanes.
// compare: x0
case_single_add:
    ldr x9, lit_one_s
    fmov s0, w9
    ldr x9, lit_three_s
    fmov s1, w9
    fadd s2, s0, s1
    fmov w0, s2
    ret

// 1.0f / 3.0f, where a double-precision detour would give the wrong last bit.
// compare: x0
case_single_div:
    ldr x9, lit_one_s
    fmov s0, w9
    ldr x9, lit_three_s
    fmov s1, w9
    fdiv s2, s0, s1
    fmov w0, s2
    ret

// 0.0f / 0.0f: ARM's default NaN, positive and quiet, with invalid-operation set. The host answers its own
// indefinite 0xffc00000 and no flag, and the rule that corrects it was written at double width only - which is how
// this case went unmeasured until the sp sweep compared a single-precision lane (docs/DECISIONS.md entry 904).
// compare: x0 x1
case_div_00_s:
    fmov s0, w5
    fmov s1, w5
    fdiv s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// 1.0f / 0.0f: +infinity and divide-by-zero, the flag the double path has set since entry 225 and this one did not.
// compare: x0 x1
case_div_one_by_zero_s:
    ldr x9, lit_one_s
    fmov s0, w9
    fmov s1, w5
    fdiv s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// A signaling NaN at single width: quieted, payload kept, invalid-operation set.
// compare: x0 x1
case_add_snan_s:
    movz w9, #0x0001
    movk w9, #0x7f80, lsl #16
    fmov s0, w9
    fmov s1, w5
    fadd s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// 1.0f / 3.0f at nearest: the quotient's last bit is inexact and FPSR says so. The nearest path used to skip the
// function that carries the flag, so this answered 0x3eaaaaab with FPSR 0 where the oracle answers 0x10
// (docs/DECISIONS.md entry 905).
// compare: x0 x1
case_div_third_s:
    movz w9, #0x3f80
    lsl w9, w9, #16
    fmov s0, w9
    movz w9, #0x4040
    lsl w9, w9, #16
    fmov s1, w9
    fdiv s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// The largest single times 2.0f: +infinity with overflow and inexact.
// compare: x0 x1
case_mul_overflow_s:
    movz w9, #0x7f7f
    movk w9, #0xffff, lsl #16
    fmov s0, w9
    movz w9, #0x4000
    lsl w9, w9, #16
    fmov s1, w9
    fmul s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// The smallest normal times 0.3f: a subnormal result that is inexact, so underflow and inexact together.
// compare: x0 x1
case_mul_underflow_s:
    movz w9, #0x0080
    lsl w9, w9, #16
    fmov s0, w9
    movz w9, #0x9999
    movk w9, #0x3e99, lsl #16
    fmov s1, w9
    fmul s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// The control: the same smallest normal times 0.5f is a subnormal result that is exact, and raises nothing. A rule that
// raised underflow for every tiny result would pass the case above and fail this one.
// A denormal input with the bit set reads as zero and raises the input-denormal bit, so a denormal times 1.0f is zero
// with 0x80 rather than the denormal itself. The host cannot answer this one: with DAZ set it records nothing, so the
// translated path tests the operand itself (docs/DECISIONS.md entry 907).
// compare: x0 x1
case_mul_dazin_s:
    movz x9, #0x0100, lsl #16
    msr fpcr, x9
    movz w9, #0x0001
    fmov s0, w9
    movz w9, #0x3f80
    lsl w9, w9, #16
    fmov s1, w9
    fmul s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    msr fpcr, xzr
    ret

// compare: x0 x1
case_mul_exact_small_s:
    movz w9, #0x0080
    lsl w9, w9, #16
    fmov s0, w9
    movz w9, #0x3f00
    lsl w9, w9, #16
    fmov s1, w9
    fmul s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    ret

// FPCR.FZ set, single width: the smallest normal times 0.5f is a denormal result, and the architecture writes zero with
// underflow rather than the denormal. Paired with `case_mul_exact_small_s`, which is the same product with the bit clear
// and answers 0x00400000 with nothing raised. The interpreter ignored this bit while the translated code honoured it, so
// the two sides of the pair row disagreed the moment a case set it (docs/DECISIONS.md entry 906).
// compare: x0 x1
case_mul_fz_s:
    movz x9, #0x0100, lsl #16
    msr fpcr, x9
    movz w9, #0x0080
    lsl w9, w9, #16
    fmov s0, w9
    movz w9, #0x3f00
    lsl w9, w9, #16
    fmov s1, w9
    fmul s2, s0, s1
    fmov w0, s2
    mrs x1, fpsr
    msr fpcr, xzr
    ret

// The same rule at double width: the smallest normal times 0.5 is 0x0008000000000000, and with the bit set it is zero
// with underflow and not inexact. The emitted path used to report both, because it read the host's underflow and precision
// bits straight into FPSR (docs/DECISIONS.md entry 907).
// compare: x0 x1
case_mul_fz_d:
    movz x9, #0x0100, lsl #16
    msr fpcr, x9
    movz x9, #0x0010, lsl #48
    fmov d0, x9
    movz x9, #0x3fe0, lsl #48
    fmov d1, x9
    fmul d2, d0, d1
    fmov x0, d2
    mrs x1, fpsr
    msr fpcr, xzr
    ret

    .align 3
lit_one_s:
    AA_DATA b4_1
    .quad 0x3f800000
    AA_DATA_END b4_1
lit_three_s:
    AA_DATA b4_2
    .quad 0x40400000
    AA_DATA_END b4_2

in:
    AA_DATA b4_3
    .quad 0x7ff8000000000001   // quiet NaN, payload 1
    AA_DATA_END b4_3
    AA_DATA b4_4
    .quad 0x7ff0000000000002   // signaling NaN, payload 2
    AA_DATA_END b4_4
    AA_DATA b4_5
    .quad 0x3ff0000000000000   // 1.0
    AA_DATA_END b4_5
    AA_DATA b4_6
    .quad 0x4008000000000000   // 3.0
    AA_DATA_END b4_6
    AA_DATA b4_7
    .quad 0x0000000000000001   // smallest denormal
    AA_DATA_END b4_7
    AA_DATA b4_8
    .quad 0x8000000000000000   // -0.0
    AA_DATA_END b4_8
    AA_DATA b4_9
    .quad 0x7ff0000000000000   // +infinity
    AA_DATA_END b4_9
    AA_DATA b4_10
    .quad 0x3fd5555555555555   // 1/3 to double precision
    AA_DATA_END b4_10
