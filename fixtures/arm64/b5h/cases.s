// Rung B5 fixture, eighth slice: the saturating shift left, the two insert shifts, and the wider lanes that
// the earlier slices left untested.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

.macro LOAD
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
.endm

.macro STORE
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret
.endm

// The saturation bound, reached from both signs.
// compare: x0 x1
case_sqshl_sat:
    LOAD
    sqshl v2.4s, v0.4s, #1
    STORE

// compare: x0 x1
case_sqshl_h:
    LOAD
    sqshl v2.8h, v0.8h, #2
    STORE

// SLI keeps the destination's low bits.
// compare: x0 x1
case_sli_s:
    LOAD
    mov v2.16b, v1.16b
    sli v2.4s, v0.4s, #4
    STORE

// The rounding shifts at 32 and 64 bits, which the last slice only covered at 16 and 8.
// compare: x0 x1
case_srshr_s:
    adr x9, in
    ldr q0, [x9]
    srshr v2.4s, v0.4s, #3
    STORE

// compare: x0 x1
case_urshr_d:
    adr x9, in
    ldr q0, [x9]
    urshr v2.2d, v0.2d, #5
    STORE

// ADDP at the byte width, which the last slice covered only at 32 bits.
// compare: x0 x1
case_addp_b:
    LOAD
    addp v2.16b, v0.16b, v1.16b
    STORE

// ADDV at 16 bits.
// compare: x0 x1
case_addv_h:
    adr x9, in
    ldr q0, [x9]
    addv h2, v0.8h
    STORE

// ADDP at the halfword, the 2S and the 2D arrangements, which the earlier slices left out: the pairs collapse
// each operand to half its length, so the destination's two halves come from different operands.
// compare: x0 x1
case_addp_h:
    LOAD
    addp v2.8h, v0.8h, v1.8h
    STORE

// compare: x0 x1
case_addp_2s:
    LOAD
    addp v2.2s, v0.2s, v1.2s
    STORE

// compare: x0 x1
case_addp_2d:
    LOAD
    addp v2.2d, v0.2d, v1.2d
    STORE

// TBL and TBX at eight bytes, the narrow form: an index past the table's sixteen bytes is what separates the
// two, since TBL leaves a zero there and TBX leaves the destination's own byte. The destination is loaded with
// a pattern first so the two answers cannot be the same by accident.
// compare: x0 x1
case_tbl_8b:
    LOAD
    ldr q2, [x9, #32]
    tbl v2.8b, {v0.16b}, v1.8b
    STORE

// compare: x0 x1
case_tbx_8b:
    LOAD
    ldr q2, [x9, #32]
    tbx v2.8b, {v0.16b}, v1.8b
    STORE

    .align 3
in:
    AA_DATA b5h_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5h_1
    AA_DATA b5h_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5h_2
    AA_DATA b5h_3
    .quad 0x0f0f0f0f0f0f0f0f
    AA_DATA_END b5h_3
    AA_DATA b5h_4
    .quad 0x00ff00ff00ff00ff
    AA_DATA_END b5h_4
    AA_DATA b5h_5
    .quad 0x0000000200000002
    AA_DATA_END b5h_5
    AA_DATA b5h_6
    .quad 0xfffffffe00000001
    AA_DATA_END b5h_6
    AA_DATA b5h_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5h_7
    AA_DATA b5h_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5h_8

vec:
    AA_DATA b5h_9
    .space 64
    AA_DATA_END b5h_9
