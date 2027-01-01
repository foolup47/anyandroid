// Rung B4 fixture, second slice: the conversions between the widths and the integer registers, the compare
// and the select, the square root, the round-to-integral family, and the rounding modes those can be asked
// for through FPCR (docs/DECISIONS.md entry 170).
//
// Each case returns its result in x0, and the cases that touch FPCR return what the register reads back in
// x1, so a mode the interpreter ignored cannot hide behind a result that happened to be right.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// 1/3 narrowed to a single, in each of the four rounding modes.
// compare: x0 x1
case_fcvt_rn:
    ldr x9, lit_rn
    msr fpcr, x9
    fmov d0, x7
    fcvt s2, d0
    fmov w0, s2
    mrs x1, fpcr
    ret

// compare: x0 x1
case_fcvt_rp:
    ldr x9, lit_rp
    msr fpcr, x9
    fmov d0, x7
    fcvt s2, d0
    fmov w0, s2
    mrs x1, fpcr
    ret

// compare: x0 x1
case_fcvt_rm:
    ldr x9, lit_rm
    msr fpcr, x9
    fmov d0, x7
    fcvt s2, d0
    fmov w0, s2
    mrs x1, fpcr
    ret

// compare: x0 x1
case_fcvt_rz:
    ldr x9, lit_rz
    msr fpcr, x9
    fmov d0, x7
    fcvt s2, d0
    fmov w0, s2
    mrs x1, fpcr
    ret

// The saturation bounds, in both directions.
// compare: x0 x1
case_cvtz_inf:
    fmov d0, x6
    fcvtzs w0, d0
    fcvtzs x1, d0
    ret

// compare: x0 x1
case_cvtz_nan:
    fmov d0, x0
    fcvtzs w0, d0
    fcvtzs x1, d0
    ret

// compare: x0 x1
case_cvtz_neg:
    ldr x9, lit_neg15
    fmov d0, x9
    fcvtzs w0, d0
    fcvtzs x1, d0
    ret

// compare: x0 x1
case_cvtzu_neg:
    ldr x9, lit_neg15
    fmov d0, x9
    fcvtzu w0, d0
    fcvtzu x1, d0
    ret

// compare: x0 x1
case_cvtzu_inf:
    fmov d0, x6
    fcvtzu w0, d0
    fcvtzu x1, d0
    ret

// fcvtzu of a negative that truncates exactly: invalid and no inexact. The case that shows the fix does not clear a
// flag it should keep, since there is nothing here for the host to have raised (docs/DECISIONS.md entry 920).
// compare: x0 x1
case_cvtzu_exact_neg:
    ldr x9, lit_neg_one
    fmov d0, x9
    fcvtzu w0, d0
    fcvtzu x1, d0
    ret

// fcvtzu of a negative outside both unsigned ranges: invalid and no inexact.
// compare: x0 x1
case_cvtzu_big_neg:
    ldr x9, lit_neg_big
    fmov d0, x9
    fcvtzu w0, d0
    fcvtzu x1, d0
    ret

// Integers back to floating point, both widths, both signs.
// compare: x0 x1 x2
case_scvtf_neg:
    ldr x9, lit_neg15
    fmov d0, x9
    fcvtzs w2, d0
    scvtf s3, w2
    fmov w0, s3
    scvtf d4, x2
    fmov x1, d4
    ret

// compare: x0 x1 x2
case_ucvtf:
    mov w2, #7
    ucvtf s3, w2
    fmov w0, s3
    ucvtf d4, w2
    fmov x1, d4
    ret

// The compare, in its three outcomes and against a NaN.
// compare: x0
case_cmp_lt:
    fmov d0, x7
    fmov d1, x3
    fcmp d0, d1
    mrs x0, nzcv
    ret

// compare: x0
case_cmp_eq:
    fmov d0, x2
    fcmp d0, d0
    mrs x0, nzcv
    ret

// compare: x0
case_cmp_nan:
    fmov d0, x0
    fmov d1, x3
    fcmp d0, d1
    mrs x0, nzcv
    ret

// The select follows the flags the compare left.
// compare: x0
case_sel_eq:
    fmov d0, x2
    fmov d1, x3
    fcmp d0, d0
    fcsel d2, d1, d0, eq
    fmov x0, d2
    ret

// compare: x0
case_sel_ne:
    fmov d0, x2
    fmov d1, x3
    fcmp d0, d0
    fcsel d2, d1, d0, ne
    fmov x0, d2
    ret

// compare: x0
case_sqrt:
    fmov d0, x3
    fsqrt d2, d0
    fmov x0, d2
    ret

// Round to integral: ties to even, toward zero, and the mode-directed form under round-toward-minus-infinity.
// compare: x0
case_frint_n:
    ldr x9, lit_twofive
    fmov d0, x9
    frintn d2, d0
    fmov x0, d2
    ret

// compare: x0
case_frint_z:
    ldr x9, lit_neg15
    fmov d0, x9
    frintz d2, d0
    fmov x0, d2
    ret

// compare: x0 x1
case_frint_mode:
    ldr x9, lit_rm
    msr fpcr, x9
    ldr x9, lit_neg15
    fmov d0, x9
    frinti d2, d0
    fmov x0, d2
    mrs x1, fpcr
    ret

    .align 3
lit_rn:
    AA_DATA b4b_1
    .quad 0x00000000
    AA_DATA_END b4b_1
lit_rp:
    AA_DATA b4b_2
    .quad 0x00400000
    AA_DATA_END b4b_2
lit_rm:
    AA_DATA b4b_3
    .quad 0x00800000
    AA_DATA_END b4b_3
lit_rz:
    AA_DATA b4b_4
    .quad 0x00c00000
    AA_DATA_END b4b_4
lit_neg15:
    AA_DATA b4b_5
    .quad 0xbff8000000000000
    AA_DATA_END b4b_5
lit_neg_one:
    AA_DATA b4b_15
    .quad 0xbff0000000000000   // -1.0, exact in both widths
    AA_DATA_END b4b_15
lit_neg_big:
    AA_DATA b4b_16
    .quad 0xc2d0000000000000   // -2^40, exact and outside both unsigned ranges
    AA_DATA_END b4b_16
lit_twofive:
    AA_DATA b4b_6
    .quad 0x4004000000000000
    AA_DATA_END b4b_6

in:
    AA_DATA b4b_7
    .quad 0x7ff8000000000001   // quiet NaN, payload 1
    AA_DATA_END b4b_7
    AA_DATA b4b_8
    .quad 0x7ff0000000000002   // signaling NaN, payload 2
    AA_DATA_END b4b_8
    AA_DATA b4b_9
    .quad 0x3ff0000000000000   // 1.0
    AA_DATA_END b4b_9
    AA_DATA b4b_10
    .quad 0x4008000000000000   // 3.0
    AA_DATA_END b4b_10
    AA_DATA b4b_11
    .quad 0x0000000000000001   // smallest denormal
    AA_DATA_END b4b_11
    AA_DATA b4b_12
    .quad 0x8000000000000000   // -0.0
    AA_DATA_END b4b_12
    AA_DATA b4b_13
    .quad 0x7ff0000000000000   // +infinity
    AA_DATA_END b4b_13
    AA_DATA b4b_14
    .quad 0x3fd5555555555555   // 1/3 to double precision
    AA_DATA_END b4b_14
