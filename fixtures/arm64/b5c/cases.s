// Rung B5 fixture, third slice: building a vector without memory (movi, mvni, dup), and the post- and
// pre-indexed vector pair modes that B5b decoded but never exercised.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// compare: x0 x1
case_movi_b:
    movi v0.16b, #0x5a
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_movi_s:
    movi v0.4s, #0x5a
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_movi_shift:
    movi v0.4s, #0x5a, lsl #8
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_mvni_s:
    mvni v0.4s, #0x5a
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_dup_w:
    dup v0.4s, w2
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_dup_h:
    dup v0.8h, w3
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_dup_elem:
    adr x9, in
    ldr q0, [x9]
    dup v1.4s, v0.s[1]
    adr x10, vec
    str q1, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// The post-indexed pair load: the base moves by 32 and the two vectors come from where it was.
// compare: x0 x1
case_ldp_post:
    adr x9, in
    ldp q0, q1, [x9], #32
    adr x10, vec
    stp q0, q1, [x10]
    sub x11, x9, x9
    ldr x0, [x10]
    ldr x1, [x10, #16]
    ret

// The pre-indexed pair store: the base moves first, and the vectors land above it.
// compare: x0 x1
case_stp_pre:
    adr x9, in
    ldp q0, q1, [x9]
    adr x9, vec
    stp q0, q1, [x9, #32]!
    ldr x0, [x9]
    ldr x1, [x9, #16]
    ret

    .align 3
// The unscaled and immediate forms the object spends most of its words on (docs/DECISIONS.md entry 676). These are the
// corpus's blind spot: `ldur` is 112,090 words of the object and `movz` 137,063, and before this fixture no case stopped
// on either, so the stop count could shrink while the game still could not execute its own instructions.
// compare: x0 x1
case_ldur_x:
    adr x10, vec
    ldur x0, [x10, #3]
    ldur x1, [x10, #-5]
    ret

// compare: x0 x1
case_ldur_w:
    adr x10, vec
    ldur w0, [x10, #7]
    ldur w1, [x10, #-9]
    ret

// compare: x0 x1
case_ldur_q:
    adr x10, vec
    ldur q0, [x10, #16]
    ldur q1, [x10, #32]
    stur q0, [x10, #64]
    stur q1, [x10, #80]
    ldur x0, [x10, #64]
    ldur x1, [x10, #72]
    ret

// compare: x0 x1
case_stur_x:
    adr x10, vec
    stur x3, [x10, #11]
    stur x4, [x10, #-13]
    ldur x0, [x10, #11]
    ldur x1, [x10, #-13]
    ret

// compare: x0 x1
case_stur_d:
    adr x10, vec
    stur d0, [x10, #21]
    stur d1, [x10, #-29]
    ldur x0, [x10, #21]
    ldur x1, [x10, #-29]
    ret

// compare: x0 x1
case_movz_x:
    movz x0, #0xbeef
    movz x1, #0x1234, lsl #32
    ret

// compare: x0 x1
case_movk_x:
    movz x0, #0x1111
    movk x0, #0x2222, lsl #16
    movz x1, #0x3333
    movk x1, #0x4444, lsl #48
    ret

// compare: x0 x1
case_and_bitmask:
    movz x0, #0xffff
    and x1, x0, #0x00ff00ff00ff00ff
    and x0, x0, #0xfffffffffffffffe
    ret

// The FP immediate under `movi`'s mask, one case per form (docs/DECISIONS.md entry 677). `fmov v0.4s, #1.0` is
// 0x4f03f600, `fmov v0.2d, #1.0` is 0x6f03f600, and the interpreter used to run both through the integer MOVI path, which
// gave 0x00007000 per lane. These cases are compared against the oracle, so the reference is what says the value is right.
// compare: x0 x1
case_fmov_imm_s:
    fmov v0.4s, #1.0
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_fmov_imm_s_half:
    fmov v0.4s, #0.5
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_fmov_imm_s_neg:
    fmov v0.4s, #-1.0
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_fmov_imm_s_two:
    fmov v0.4s, #2.0
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_fmov_imm_d:
    fmov v0.2d, #1.0
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_fmov_imm_d_half:
    fmov v0.2d, #0.5
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// The 32-bit compare-and-branch, which no committed case executed while the table's four compare-and-branch rows all
// shared a mask that left bit 31 free (docs/DECISIONS.md entry 677). One taken path, so both engines agree on x0 and x1.
// compare: x0 x1
case_cbz_w:
    mov w1, #0
    cbz w1, 1f
    mov x0, #0x11
    mov x1, #0x11
    b 2f
1:  mov x0, #0x22
    mov x1, #0x22
2:  ret

// The register-offset load, 32-bit, x2 form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_ldr_reg_lsl:
    adr x10, vec
    mov w9, #0x1234
    mov x11, #8
    str w9, [x10, #8]
    ldr w0, [x10, x11]
    mov x1, #0x1234
    ret

// The register-offset load, 32-bit, x2, form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_ldr_reg_lsl_s:
    adr x10, vec
    mov w9, #0x1234
    mov x11, #2
    str w9, [x10, #8]
    ldr w0, [x10, x11, lsl #2]
    mov x1, #0x1234
    ret

// The register-offset load, 32-bit, w2 form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_ldr_reg_uxtw:
    adr x10, vec
    mov w9, #0x1234
    mov w11, #8
    str w9, [x10, #8]
    ldr w0, [x10, w11, uxtw #0]
    mov x1, #0x1234
    ret

// The register-offset load, 64-bit, w2 form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_ldr_reg_x_uxtw:
    adr x10, vec
    mov x9, #0x1234
    mov w11, #8
    str x9, [x10, #8]
    ldr x0, [x10, w11, uxtw #0]
    mov x1, #0x1234
    ret

// The register-offset load, 64-bit, w2, form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_ldr_reg_x_uxtw_s:
    adr x10, vec
    mov x9, #0x1234
    mov w11, #1
    str x9, [x10, #8]
    ldr x0, [x10, w11, uxtw #3]
    mov x1, #0x1234
    ret

// The register-offset store, 32-bit, x2 form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_str_reg_lsl:
    adr x10, vec
    mov w1, #0x77
    mov x11, #8
    str w1, [x10, x11]
    ldr w0, [x10, #8]
    ret

// The register-offset store, 32-bit, x2, form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_str_reg_lsl_s:
    adr x10, vec
    mov w1, #0x77
    mov x11, #2
    str w1, [x10, x11, lsl #2]
    ldr w0, [x10, #8]
    ret

// The register-offset store, 32-bit, w2 form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_str_reg_uxtw:
    adr x10, vec
    mov w1, #0x77
    mov w11, #8
    str w1, [x10, w11, uxtw #0]
    ldr w0, [x10, #8]
    ret

// The register-offset store, 32-bit, w2, form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_str_reg_uxtw_s:
    adr x10, vec
    mov w1, #0x77
    mov w11, #2
    str w1, [x10, w11, uxtw #2]
    ldr w0, [x10, #8]
    ret

// The register-offset store, 64-bit, w2 form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_str_reg_x_uxtw:
    adr x10, vec
    mov x1, #0x77
    mov w11, #8
    str x1, [x10, w11, uxtw #0]
    ldr x0, [x10, #8]
    ret

// The register-offset store, 64-bit, w2, form (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_str_reg_x_uxtw_s:
    adr x10, vec
    mov x1, #0x77
    mov w11, #1
    str x1, [x10, w11, uxtw #3]
    ldr x0, [x10, #8]
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movn_w:
    movn w0, #0x1234
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movn_w_lsl16:
    movn w0, #0x1234, lsl #16
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movn_x_lsl16:
    movn x0, #0x1234, lsl #16
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movn_x_lsl32:
    movn x0, #0x1234, lsl #32
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movn_x_lsl48:
    movn x0, #0x1234, lsl #48
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movz_w_lsl16:
    movz w0, #0x1234, lsl #16
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movk_w:
    movz w0, #0x1111
    movk w0, #0x2222
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_movk_w_lsl16:
    movz w0, #0x1111
    movk w0, #0x2222, lsl #16
    mov x1, x0
    ret

// One encoding of the move-wide family, so every row of it has a case (docs/DECISIONS.md entry 677).
// compare: x0 x1

// `movk` with no shift, which is the hw = 0 row of the move-wide family and the one no case executed (entry 677).
// compare: x0 x1
case_movk_x_lsl0:
    movz x0, #0x1111
    movk x0, #0x2222
    mov x1, x0
    ret


// The unscaled widths, each asserted so that it can fail on the two width defects entry 677 fixed: a store that wrote
// four bytes for a byte or a halfword, and a vector `s` access that moved eight where four is the access. The marker is
// eight bytes of 0xff written around the access and read back afterwards, so a store that writes past its width shows up
// in x0 rather than passing on the one byte it was asked to write.
// compare: x0 x1
case_stur_b:
    adr x10, vec
    mov x9, #0xffffffffffffffff
    stur x9, [x10, #8]
    mov w1, #0x5a
    sturb w1, [x10, #10]
    ldur x0, [x10, #8]
    movz x1, #0xffff
    movk x1, #0xff5a, lsl #16
    movk x1, #0xffff, lsl #32
    movk x1, #0xffff, lsl #48
    ret

// compare: x0 x1
case_stur_h:
    adr x10, vec
    mov x9, #0xffffffffffffffff
    stur x9, [x10, #8]
    mov w1, #0x5a5a
    sturh w1, [x10, #10]
    ldur x0, [x10, #8]
    movz x1, #0xffff
    movk x1, #0x5a5a, lsl #16
    movk x1, #0xffff, lsl #32
    movk x1, #0xffff, lsl #48
    ret

// compare: x0 x1
case_ldur_b:
    adr x10, vec
    mov x9, #0xffffffffffffffff
    stur x9, [x10, #8]
    mov w1, #0x5a
    sturb w1, [x10, #10]
    ldurb w0, [x10, #10]
    mov x1, #0x5a
    ret

// compare: x0 x1
case_ldur_h:
    adr x10, vec
    mov x9, #0xffffffffffffffff
    stur x9, [x10, #8]
    mov w1, #0x5a5a
    sturh w1, [x10, #10]
    ldurh w0, [x10, #10]
    mov x1, #0x5a5a
    ret

// compare: x0 x1
case_stur_w:
    adr x10, vec
    mov x9, #0xffffffffffffffff
    stur x9, [x10, #8]
    movz w1, #0x5678
    movk w1, #0x1234, lsl #16
    stur w1, [x10, #12]
    ldur x0, [x10, #8]
    movz x1, #0xffff
    movk x1, #0x1234, lsl #32
    movk x1, #0x5678, lsl #48
    ret

// The `s` store: four bytes over a marker, read back eight, so a store that moved eight shows the marker gone.
// compare: x0 x1
case_stur_s:
    adr x10, vec
    mov x9, #0xffffffffffffffff
    stur x9, [x10, #8]
    stur x9, [x10, #16]
    mov w1, #0x3f800000
    dup v1.4s, w1
    stur s1, [x10, #13]
    ldur x0, [x10, #13]
    movz x1, #0x3f80, lsl #16
    movk x1, #0xffff, lsl #32
    movk x1, #0xffff, lsl #48
    ret

// The `s` load: four bytes in, and the rest of the vector zero. v0 starts as 0xff.. in its low half, so a load that
// read eight bytes leaves 0xffffffff in the top half of the low 64 bits and this reds.
// compare: x0 x1
case_ldur_s:
    adr x10, vec
    mov w1, #0x3f800000
    dup v1.4s, w1
    stur s1, [x10, #13]
    mov x9, #0xffffffffffffffff
    fmov d0, x9
    ldur s0, [x10, #13]
    fmov x0, d0
    mov x1, #0x3f800000
    ret

// compare: x0 x1
case_ldur_d:
    adr x10, vec
    movz x1, #0x1234
    fmov d1, x1
    stur d1, [x10, #8]
    ldur d0, [x10, #8]
    fmov x0, d0
    ret


// `mrs` of the condition flags, the one declared arm no committed case and no object word reached (entry 677).
// compare: x0 x1
case_mrs_nzcv:
    movz x1, #0
    mrs x0, nzcv
    ret


// The byte and doubleword `dup` widths, which the sp-sweep used to be the only case for and which the sweep now skips
// (entry 677).
// compare: x0 x1
case_dup_b:
    dup v0.8b, w1
    adr x10, vec
    str d0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_dup_d:
    dup v0.2d, x1
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret


in:
    AA_DATA b5c_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5c_1
    AA_DATA b5c_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5c_2
    AA_DATA b5c_3
    .quad 0x00000000000000a5
    AA_DATA_END b5c_3
    AA_DATA b5c_4
    .quad 0x0000000012345678
    AA_DATA_END b5c_4
    AA_DATA b5c_5
    .quad 0x0000000000000001
    AA_DATA_END b5c_5
    AA_DATA b5c_6
    .quad 0x8000000000000000
    AA_DATA_END b5c_6
    AA_DATA b5c_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5c_7
    AA_DATA b5c_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5c_8

// The five words no committed case reached until 677's reconciliation row ran without the object on the host: the four
// HINT-space no-ops the translator has an arm for and no corpus exercised, and a 64-bit `cbnz`. They are one word each
// besides the setup, because what is being proved is that the arm is reached and that both engines treat the word the same
// way, not that the instruction does something visible (docs/DECISIONS.md entry 677).
// compare: x0 x1
case_autiasp:
    mov x0, #0x11
    mov x1, #0x22
    autiasp
    ret

// compare: x0 x1
case_paciasp:
    mov x0, #0x11
    mov x1, #0x22
    paciasp
    ret

// compare: x0 x1
case_bti:
    mov x0, #0x11
    mov x1, #0x22
    bti c
    ret

// compare: x0 x1
case_yield:
    mov x0, #0x11
    mov x1, #0x22
    yield
    ret

// compare: x0 x1
case_cbnz_w:
    mov w0, #1
    mov x1, #0x22
    cbnz w0, 1f
    mov x1, #0x33
1:  ret

// compare: x0 x1
case_cbnz_x:
    mov x0, #1
    mov x1, #0x22
    cbnz x0, 1f
    mov x1, #0x33
1:  ret

vec:
    AA_DATA b5c_9
    .space 96
    AA_DATA_END b5c_9

// The 32-bit logical families and rev, which P0's executed stream refused 965 times before entry 716: one case per form, so
// the form-coverage row has a committed case for each of them (docs/DECISIONS.md entry 716). Each case writes only the two
// registers it declares for comparison, because a case that writes a third one is a register nothing checks.

// compare: x0 x1
case_and_reg_w:
    mov w0, #0x3f
    mov w1, #0x0f
    and w0, w0, w1
    ret

// compare: x0 x1
case_orr_reg_w:
    mov w0, #0x30
    mov w1, #0x0f
    orr w0, w0, w1
    ret

// compare: x0 x1
case_eor_reg_w:
    mov w0, #0xf0
    mov w1, #0x0f
    eor w0, w0, w1, lsr #4
    ret

// compare: x0 x1
case_and_imm_w:
    mov w0, #0xff
    and w0, w0, #0x3f
    mov w1, w0
    ret

// compare: x0 x1
case_rev_w:
    mov w0, #0x3344
    movk w0, #0x1122, lsl #16
    rev w0, w0
    mov w1, w0
    ret
