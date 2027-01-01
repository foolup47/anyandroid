// Rung B5 fixture, ninth slice: the saturating subtracts, and the 64-bit lane the earlier slices left out of
// the saturating adds.
//
// Each case puts both operands next to each other in `in` and carries the result out of the vector register
// with the same STORE the earlier slices use, so the comparison is on the bits the operation produced. The
// values sit on both saturation bounds at every lane width: a lane at the bottom of its signed range minus
// one, a lane at zero minus one in the unsigned form, and a lane at the top of its range plus one.

    .include "data-ranges.inc"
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
// compare: x0 x1
case_sqsub_b:
    LOADQ 0, 16
    sqsub v2.16b, v0.16b, v1.16b
    STORE

// compare: x0 x1
case_sqsub_h:
    LOADQ 32, 48
    sqsub v2.8h, v0.8h, v1.8h
    STORE

// compare: x0 x1
case_sqsub_s:
    LOADQ 64, 80
    sqsub v2.4s, v0.4s, v1.4s
    STORE

// compare: x0 x1
case_sqsub_d:
    LOADQ 96, 112
    sqsub v2.2d, v0.2d, v1.2d
    STORE

// UQSUB clamps at zero rather than at the bottom of a signed range.
// compare: x0 x1
case_uqsub_b:
    LOADQ 0, 16
    uqsub v2.16b, v0.16b, v1.16b
    STORE

// compare: x0 x1
case_uqsub_h:
    LOADQ 32, 48
    uqsub v2.8h, v0.8h, v1.8h
    STORE

// compare: x0 x1
case_uqsub_s:
    LOADQ 64, 80
    uqsub v2.4s, v0.4s, v1.4s
    STORE

// compare: x0 x1
case_uqsub_d:
    LOADQ 96, 112
    uqsub v2.2d, v0.2d, v1.2d
    STORE

// The 64-bit lane for the saturating adds, which entry 179's slice covered at 8, 16 and 32 bits only.
// compare: x0 x1
case_sqadd_d:
    LOADQ 96, 112
    sqadd v2.2d, v0.2d, v1.2d
    STORE

// compare: x0 x1
case_uqadd_d:
    LOADQ 96, 112
    uqadd v2.2d, v0.2d, v1.2d
    STORE

// The 64-bit-vector forms, where Q is clear and only the low half is written.
// compare: x0 x1
case_sqsub_8b:
    LOADQ 0, 16
    sqsub v2.8b, v0.8b, v1.8b
    STORE

// compare: x0 x1
case_uqsub_4h:
    LOADQ 32, 48
    uqsub v2.4h, v0.4h, v1.4h
    STORE

    .align 3
// The cumulative saturation bit through a subtract, read out of FPSR rather than carried in a vector register: an
// unsigned byte lane and a signed halfword lane each clamp at a bound, and `mrs` reads the bit after each with FPSR
// cleared in between, so the case shows both that the bit is set and that it is set by this instruction rather than
// left over (docs/DECISIONS.md entry 921).
// compare: x0 x1
case_sub_qc:
    LOADQ 0, 16
    msr fpsr, xzr
    uqsub v2.16b, v0.16b, v1.16b
    mrs x0, fpsr
    msr fpsr, xzr
    LOADQ 32, 48
    sqsub v2.8h, v0.8h, v1.8h
    mrs x1, fpsr
    ret

in:
    AA_DATA b5i_1
    .quad 0x8080808080808080   // 0: sixteen bytes at the bottom of the signed byte range
    AA_DATA_END b5i_1
    AA_DATA b5i_2
    .quad 0x0101010101010101   // 8
    AA_DATA_END b5i_2
    AA_DATA b5i_3
    .quad 0x0101010101010101   // 16: the subtrahend
    AA_DATA_END b5i_3
    AA_DATA b5i_4
    .quad 0xffffffffffffffff   // 24
    AA_DATA_END b5i_4
    AA_DATA b5i_5
    .quad 0x8000800080008000   // 32: eight halfwords at the bottom of the signed range
    AA_DATA_END b5i_5
    AA_DATA b5i_6
    .quad 0x0001000100010001   // 40
    AA_DATA_END b5i_6
    AA_DATA b5i_7
    .quad 0x0001000100010001   // 48
    AA_DATA_END b5i_7
    AA_DATA b5i_8
    .quad 0xffffffffffffffff   // 56
    AA_DATA_END b5i_8
    AA_DATA b5i_9
    .quad 0x8000000080000000   // 64: four words at the bottom of the signed range
    AA_DATA_END b5i_9
    AA_DATA b5i_10
    .quad 0x0000000100000001   // 72
    AA_DATA_END b5i_10
    AA_DATA b5i_11
    .quad 0x0000000100000001   // 80
    AA_DATA_END b5i_11
    AA_DATA b5i_12
    .quad 0xffffffffffffffff   // 88
    AA_DATA_END b5i_12
    AA_DATA b5i_13
    .quad 0x8000000000000000   // 96: two doublewords at the bottom of the signed range
    AA_DATA_END b5i_13
    AA_DATA b5i_14
    .quad 0x0000000000000001   // 104
    AA_DATA_END b5i_14
    AA_DATA b5i_15
    .quad 0x0000000000000001   // 112
    AA_DATA_END b5i_15
    AA_DATA b5i_16
    .quad 0xffffffffffffffff   // 120
    AA_DATA_END b5i_16

vec:
    AA_DATA b5i_17
    .space 64
    AA_DATA_END b5i_17
