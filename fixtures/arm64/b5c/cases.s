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

vec:
    AA_DATA b5c_9
    .space 96
    AA_DATA_END b5c_9
