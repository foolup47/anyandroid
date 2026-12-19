// Rung B5 fixture, first slice: the vector lanes are addressable. A 128-bit vector moves to and from memory
// as a unit, a lane comes out with UMOV at every width, and a general register goes into a lane with MOV.
// What this slice does not do is arithmetic on the lanes; that is the next slice, and the entry says so.
//
// The harness compares eight general registers and the flags, so every case carries its answer out through
// UMOV or through a store and a load: the comparison is on the bytes the vector actually held.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// A vector in and out of memory, at the two halves.
// compare: x0 x1
case_ldst_round:
    adr x9, in
    ldr q0, [x9]
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// The same with an immediate offset, so the scaling is exercised rather than assumed.
// compare: x0 x1
case_ldst_offset:
    adr x9, in
    ldr q0, [x9, #16]
    adr x10, vec
    str q0, [x10, #16]
    ldr x0, [x10, #16]
    ldr x1, [x10, #24]
    ret

// Every lane width out of the same vector.
// compare: x0 x1
case_umov_b:
    adr x9, in
    ldr q0, [x9]
    umov w0, v0.b[3]
    umov w1, v0.b[15]
    ret

// compare: x0 x1
case_umov_h:
    adr x9, in
    ldr q0, [x9]
    umov w0, v0.h[0]
    umov w1, v0.h[7]
    ret

// compare: x0 x1
case_umov_s:
    adr x9, in
    ldr q0, [x9]
    umov w0, v0.s[1]
    umov w1, v0.s[3]
    ret

// compare: x0 x1
case_umov_d:
    adr x9, in
    ldr q0, [x9]
    mov x0, v0.d[0]
    mov x1, v0.d[1]
    ret

// An insert touches the lane it names and nothing else.
// compare: x0 x1
case_movins_b:
    adr x9, in
    ldr q0, [x9]
    mov v0.b[1], w2
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// compare: x0 x1
case_movins_s:
    adr x9, in
    ldr q0, [x9]
    mov v0.s[2], w3
    adr x10, vec
    str q0, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

    .align 3
in:
    AA_DATA b5a_1
    .quad 0x0123456789abcdef
    AA_DATA_END b5a_1
    AA_DATA b5a_2
    .quad 0xfedcba9876543210
    AA_DATA_END b5a_2
    AA_DATA b5a_3
    .quad 0x00000000000000a5
    AA_DATA_END b5a_3
    AA_DATA b5a_4
    .quad 0x0000000012345678
    AA_DATA_END b5a_4
    AA_DATA b5a_5
    .quad 0x0000000000000001
    AA_DATA_END b5a_5
    AA_DATA b5a_6
    .quad 0x8000000000000000
    AA_DATA_END b5a_6
    AA_DATA b5a_7
    .quad 0x7ff0000000000000
    AA_DATA_END b5a_7
    AA_DATA b5a_8
    .quad 0x3fd5555555555555
    AA_DATA_END b5a_8

vec:
    AA_DATA b5a_9
    .space 64
    AA_DATA_END b5a_9
