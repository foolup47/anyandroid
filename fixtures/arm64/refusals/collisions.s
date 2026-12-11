// The three decode collisions this layer has had, each as a case whose result distinguishes the right
// interpretation from the wrong one. They are compared against the oracle like any rung fixture, so the
// regression does not depend on the interpreter's own classification of anything.
//
//   entry 168: the pair arm claimed the SIMD forms (V not in the mask) and moved x registers.
//   entry 171: the general load and store arms claimed the SIMD forms (V not in the mask).
//   entry 173: the lane insert claimed the vector ORR (bit 21 not in the mask).

    .text
    .global _start

_start:
    ret

// A narrowing conversion, which the lane-copy arm used to swallow: the wrong answer is the low half of the
// double, 0x55555555, and the right one is 0x3eaaaaab.
case_collision_fcvt:
    fmov d0, x7
    fcvt s2, d0
    fmov w0, s2
    ret

// A vector ORR, which the insert arm used to swallow: the wrong answer leaves the lane alone.
case_collision_orr:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #16]
    orr v2.16b, v0.16b, v1.16b
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// A 128-bit store, which the general store arm used to swallow as an eight-byte store.
case_collision_pair:
    movi v0.16b, #0x5a
    adr x9, vec
    str q0, [x9]
    ldr x0, [x9]
    ldr x1, [x9, #8]
    ret

    .align 3
in:
    .quad 0x0123456789abcdef
    .quad 0xfedcba9876543210
    .quad 0x00000000000000a5
    .quad 0x0000000012345678
    .quad 0x0000000000000001
    .quad 0x8000000000000000
    .quad 0x7ff0000000000000
    .quad 0x3fd5555555555555

vec:
    .space 64
