// Rung B5 fixture, seventh slice: the compare aliases that the assembler writes as their swapped originals
// (cmle, cmlt), and the rounding right shifts (srshr, urshr).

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
case_cmle_s:
    PAIR cmle v2.4s, v0.4s, v1.4s

// compare: x0 x1
case_cmlt_s:
    PAIR cmlt v2.4s, v0.4s, v1.4s

// compare: x0 x1
case_srshr_h:
    adr x9, in
    ldr q0, [x9]
    srshr v2.8h, v0.8h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_urshr_b:
    adr x9, in
    ldr q0, [x9]
    urshr v2.16b, v0.16b, #1
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

    .align 3
in:
    AA_DATA b5g_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5g_1
    AA_DATA b5g_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5g_2
    AA_DATA b5g_3
    .quad 0x0f0f0f0f0f0f0f0f
    AA_DATA_END b5g_3
    AA_DATA b5g_4
    .quad 0x00ff00ff00ff00ff
    AA_DATA_END b5g_4
    AA_DATA b5g_5
    .quad 0x0000000200000002
    AA_DATA_END b5g_5
    AA_DATA b5g_6
    .quad 0xfffffffe00000001
    AA_DATA_END b5g_6
    AA_DATA b5g_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5g_7
    AA_DATA b5g_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5g_8

vec:
    AA_DATA b5g_9
    .space 64
    AA_DATA_END b5g_9
