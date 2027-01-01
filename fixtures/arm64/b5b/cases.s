// Rung B5 fixture, second slice: the integer three-same families and the vector pair load and store.
// Each case loads its two vectors from the table, runs one operation, and stores the result to the scratch
// buffer, so the answer is compared as the bytes the vector held rather than as a single register.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// compare: x0 x1
case_add_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    add v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_add_b:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    add v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_sub_h:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    sub v2.8h, v0.8h, v1.8h
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_and_b:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    and v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_orr_b:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    orr v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_eor_b:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    eor v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// The select with three different registers, which is the only shape that can tell BSL's mask from its destination:
// the sweep's case for the form gives Vd and Vn the same bytes, so a BSL that masks with the destination passed there
// (docs/DECISIONS.md entry 923).
// compare: x0 x1
case_bsl_b:
    adr x9, in
    ldp q0, q1, [x9]
    ldr q2, [x9, #32]
    bsl v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_cmhi_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    cmhi v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_umax_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    umax v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// The pair load and the pair store, at an offset.
// compare: x0 x1
case_ldst_pair:
    adr x9, in
    ldp q0, q1, [x9]
    adr x10, vec
    stp q0, q1, [x10, #16]
    ldr x0, [x10, #16]
    ldr x1, [x10, #40]
    ret

    .align 3
in:
    AA_DATA b5b_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5b_1
    AA_DATA b5b_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5b_2
    AA_DATA b5b_3
    .quad 0x0f0f0f0f0f0f0f0f
    AA_DATA_END b5b_3
    AA_DATA b5b_4
    .quad 0x00ff00ff00ff00ff
    AA_DATA_END b5b_4
    AA_DATA b5b_5
    .quad 0x0000000000000001
    AA_DATA_END b5b_5
    AA_DATA b5b_6
    .quad 0x8000000000000000
    AA_DATA_END b5b_6
    AA_DATA b5b_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5b_7
    AA_DATA b5b_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5b_8

vec:
    AA_DATA b5b_9
    .space 96
    AA_DATA_END b5b_9
