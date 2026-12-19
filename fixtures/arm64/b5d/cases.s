// Rung B5 fixture, fourth slice: the signed and unsigned compare and min/max families, and the shifts by
// immediate. Each case loads two vectors from the table, runs one operation, and stores the result.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

.macro PAIR fn:vararg
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    \fn
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret
.endm

// compare: x0 x1
case_cmgt_s:
    PAIR cmgt v2.4s, v0.4s, v1.4s

// compare: x0 x1
case_cmeq_b:
    PAIR cmeq v2.16b, v0.16b, v1.16b

// compare: x0 x1
case_smax_h:
    PAIR smax v2.8h, v0.8h, v1.8h

// compare: x0 x1
case_smin_s:
    PAIR smin v2.4s, v0.4s, v1.4s

// compare: x0 x1
case_umin_s:
    PAIR umin v2.4s, v0.4s, v1.4s

// compare: x0 x1
case_shl_s:
    adr x9, in
    ldr q0, [x9]
    shl v2.4s, v0.4s, #3
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_sshr_h:
    adr x9, in
    ldr q0, [x9]
    sshr v2.8h, v0.8h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_ushr_b:
    adr x9, in
    ldr q0, [x9]
    ushr v2.16b, v0.16b, #1
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

    .align 3
in:
    AA_DATA b5d_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5d_1
    AA_DATA b5d_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5d_2
    AA_DATA b5d_3
    .quad 0x0f0f0f0f0f0f0f0f
    AA_DATA_END b5d_3
    AA_DATA b5d_4
    .quad 0x00ff00ff00ff00ff
    AA_DATA_END b5d_4
    AA_DATA b5d_5
    .quad 0x0000000000000001
    AA_DATA_END b5d_5
    AA_DATA b5d_6
    .quad 0x8000000000000000
    AA_DATA_END b5d_6
    AA_DATA b5d_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5d_7
    AA_DATA b5d_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5d_8

vec:
    AA_DATA b5d_9
    .space 64
    AA_DATA_END b5d_9
