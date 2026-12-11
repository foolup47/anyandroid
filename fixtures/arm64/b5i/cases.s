// Rung B5 fixture, ninth slice: the saturating subtracts, and the 64-bit lane the earlier slices left out of
// the saturating adds.
//
// Each case puts both operands next to each other in `in` and carries the result out of the vector register
// with the same STORE the earlier slices use, so the comparison is on the bits the operation produced. The
// values sit on both saturation bounds at every lane width: a lane at the bottom of its signed range minus
// one, a lane at zero minus one in the unsigned form, and a lane at the top of its range plus one.

    .text
    .global _start

_start:
    ret

.macro LOADQ off0, off1
    adr x9, in
    ldr q0, [x9, #\off0]
    ldr q1, [x9, #\off1]
.endm

.macro STORE
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret
.endm

// SQSUB at every lane width, including the two that reach the bottom of the signed range.
case_sqsub_b:
    LOADQ 0, 16
    sqsub v2.16b, v0.16b, v1.16b
    STORE

case_sqsub_h:
    LOADQ 32, 48
    sqsub v2.8h, v0.8h, v1.8h
    STORE

case_sqsub_s:
    LOADQ 64, 80
    sqsub v2.4s, v0.4s, v1.4s
    STORE

case_sqsub_d:
    LOADQ 96, 112
    sqsub v2.2d, v0.2d, v1.2d
    STORE

// UQSUB clamps at zero rather than at the bottom of a signed range.
case_uqsub_b:
    LOADQ 0, 16
    uqsub v2.16b, v0.16b, v1.16b
    STORE

case_uqsub_h:
    LOADQ 32, 48
    uqsub v2.8h, v0.8h, v1.8h
    STORE

case_uqsub_s:
    LOADQ 64, 80
    uqsub v2.4s, v0.4s, v1.4s
    STORE

case_uqsub_d:
    LOADQ 96, 112
    uqsub v2.2d, v0.2d, v1.2d
    STORE

// The 64-bit lane for the saturating adds, which entry 179's slice covered at 8, 16 and 32 bits only.
case_sqadd_d:
    LOADQ 96, 112
    sqadd v2.2d, v0.2d, v1.2d
    STORE

case_uqadd_d:
    LOADQ 96, 112
    uqadd v2.2d, v0.2d, v1.2d
    STORE

// The 64-bit-vector forms, where Q is clear and only the low half is written.
case_sqsub_8b:
    LOADQ 0, 16
    sqsub v2.8b, v0.8b, v1.8b
    STORE

case_uqsub_4h:
    LOADQ 32, 48
    uqsub v2.4h, v0.4h, v1.4h
    STORE

    .align 3
in:
    .quad 0x8080808080808080   // 0: sixteen bytes at the bottom of the signed byte range
    .quad 0x0101010101010101   // 8
    .quad 0x0101010101010101   // 16: the subtrahend
    .quad 0xffffffffffffffff   // 24
    .quad 0x8000800080008000   // 32: eight halfwords at the bottom of the signed range
    .quad 0x0001000100010001   // 40
    .quad 0x0001000100010001   // 48
    .quad 0xffffffffffffffff   // 56
    .quad 0x8000000080000000   // 64: four words at the bottom of the signed range
    .quad 0x0000000100000001   // 72
    .quad 0x0000000100000001   // 80
    .quad 0xffffffffffffffff   // 88
    .quad 0x8000000000000000   // 96: two doublewords at the bottom of the signed range
    .quad 0x0000000000000001   // 104
    .quad 0x0000000000000001   // 112
    .quad 0xffffffffffffffff   // 120

vec:
    .space 64
