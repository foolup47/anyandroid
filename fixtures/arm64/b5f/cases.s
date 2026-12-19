// Rung B5 fixture, sixth slice: the signed greater-or-equal compare, the pairwise add and the across-vector
// add, and a lane extract that must not be claimed by a three-same word.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// compare: x0 x1
case_cmge_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    cmge v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_cmge_b:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    cmge v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_addp_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    addp v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_addv_s:
    adr x9, in
    ldr q0, [x9]
    addv s2, v0.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

    .align 3
in:
    AA_DATA b5f_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5f_1
    AA_DATA b5f_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5f_2
    AA_DATA b5f_3
    .quad 0x0f0f0f0f0f0f0f0f
    AA_DATA_END b5f_3
    AA_DATA b5f_4
    .quad 0x00ff00ff00ff00ff
    AA_DATA_END b5f_4
    AA_DATA b5f_5
    .quad 0x0000000200000002
    AA_DATA_END b5f_5
    AA_DATA b5f_6
    .quad 0xfffffffe00000001
    AA_DATA_END b5f_6
    AA_DATA b5f_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5f_7
    AA_DATA b5f_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5f_8

vec:
    AA_DATA b5f_9
    .space 64
    AA_DATA_END b5f_9
