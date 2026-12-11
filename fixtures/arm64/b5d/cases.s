// Rung B5 fixture, fourth slice: the signed and unsigned compare and min/max families, and the shifts by
// immediate. Each case loads two vectors from the table, runs one operation, and stores the result.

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

case_cmgt_s:
    PAIR cmgt v2.4s, v0.4s, v1.4s

case_cmeq_b:
    PAIR cmeq v2.16b, v0.16b, v1.16b

case_smax_h:
    PAIR smax v2.8h, v0.8h, v1.8h

case_smin_s:
    PAIR smin v2.4s, v0.4s, v1.4s

case_umin_s:
    PAIR umin v2.4s, v0.4s, v1.4s

case_shl_s:
    adr x9, in
    ldr q0, [x9]
    shl v2.4s, v0.4s, #3
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

case_sshr_h:
    adr x9, in
    ldr q0, [x9]
    sshr v2.8h, v0.8h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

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
    .quad 0x0123456789abcdef
    .quad 0xfedcba9876543210
    .quad 0x0f0f0f0f0f0f0f0f
    .quad 0x00ff00ff00ff00ff
    .quad 0x0000000000000001
    .quad 0x8000000000000000
    .quad 0x7ff0000000000000
    .quad 0x3fd5555555555555

vec:
    .space 64
