// Rung B5 fixture, sixth slice: the signed greater-or-equal compare, the pairwise add and the across-vector
// add, and a lane extract that must not be claimed by a three-same word.

    .text
    .global _start

_start:
    ret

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
