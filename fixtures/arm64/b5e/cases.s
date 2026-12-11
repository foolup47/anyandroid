// Rung B5 fixture, fifth slice: the shifts by a register, and the widening shifts.

    .text
    .global _start

_start:
    ret

// USHL with a positive count in one lane and a negative one in another.
case_ushl_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #32]
    ushl v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// SSHL, which shifts arithmetically on a negative count.
case_sshl_s:
    adr x9, in
    ldr q0, [x9]
    ldr q1, [x9, #32]
    sshl v2.4s, v0.4s, v1.4s
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// USHLL: four halfwords widened to four words, shifted by two.
case_ushll_s:
    adr x9, in
    ldr q0, [x9]
    ushll v2.4s, v0.4h, #2
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret

// SSHLL: four halfwords sign-extended and widened.
case_sshll_s:
    adr x9, in
    ldr q0, [x9]
    sshll v2.4s, v0.4h, #2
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
