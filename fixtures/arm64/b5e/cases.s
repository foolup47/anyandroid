// Rung B5 fixture, fifth slice: the shifts by a register, and the widening shifts.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// USHL with a positive count in one lane and a negative one in another.
// compare: x0 x1
case_ushl_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #32]
    ushl v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// SSHL, which shifts arithmetically on a negative count.
// compare: x0 x1
case_sshl_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #32]
    sshl v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// USHLL: four halfwords widened to four words, shifted by two.
// compare: x0 x1
case_ushll_s:
    adr x9, in
    ldr q0, [x9]
    ushll v2.4s, v0.4h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// SSHLL: four halfwords sign-extended and widened.
// compare: x0 x1
case_sshll_s:
    adr x9, in
    ldr q0, [x9]
    sshll v2.4s, v0.4h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

    .align 3
in:
    AA_DATA b5e_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5e_1
    AA_DATA b5e_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5e_2
    AA_DATA b5e_3
    .quad 0x0f0f0f0f0f0f0f0f
    AA_DATA_END b5e_3
    AA_DATA b5e_4
    .quad 0x00ff00ff00ff00ff
    AA_DATA_END b5e_4
    AA_DATA b5e_5
    .quad 0x0000000200000002
    AA_DATA_END b5e_5
    AA_DATA b5e_6
    .quad 0xfffffffe00000001
    AA_DATA_END b5e_6
    AA_DATA b5e_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5e_7
    AA_DATA b5e_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5e_8

vec:
    AA_DATA b5e_9
    .space 64
    AA_DATA_END b5e_9
