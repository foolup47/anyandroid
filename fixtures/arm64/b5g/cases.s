// Rung B5 fixture, seventh slice: the compare aliases that the assembler writes as their swapped originals
// (cmle, cmlt), and the rounding right shifts (srshr, urshr).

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

case_cmle_s:
    PAIR cmle v2.4s, v0.4s, v1.4s

case_cmlt_s:
    PAIR cmlt v2.4s, v0.4s, v1.4s

case_srshr_h:
    adr x9, in
    ldr q0, [x9]
    srshr v2.8h, v0.8h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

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
    .quad 0x0123456789abcdef
    .quad 0xfedcba9876543210
    .quad 0x0f0f0f0f0f0f0f0f
    .quad 0x00ff00ff00ff00ff
    .quad 0x0000000200000002
    .quad 0xfffffffe00000001
    .quad 0x7ff0000000000000
    .quad 0x3fd5555555555555

vec:
    .space 64
