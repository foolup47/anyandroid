// Rung B5 fixture, tenth slice: the integer multiply family - MUL, MLA and MLS.
//
// MUL keeps the low half of each product, so the values are chosen to wrap at every width: a lane of 0xff
// times 0xff is 0x01 in a byte lane, and the same at 16 and 32 bits. MLA and MLS accumulate into the
// destination, so the destination is loaded with a pattern first and the difference between adding and
// subtracting the product is visible in the answer.

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

.macro LOADQ off0, off1, off2
    adr x9, in
    ldr q0, [x9, #\off0]
    ldr q1, [x9, #\off1]
    ldr q2, [x9, #\off2]
.endm

.macro STORE
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret
.endm

// MUL at every width it exists at. There is no 64-bit lane form, so the widths are 8, 16 and 32.
// compare: x0 x1
case_mul_b:
    LOADQ 0, 16, 32
    mul v2.16b, v0.16b, v1.16b
    STORE

// compare: x0 x1
case_mul_h:
    LOADQ 0, 16, 32
    mul v2.8h, v0.8h, v1.8h
    STORE

// compare: x0 x1
case_mul_s:
    LOADQ 0, 16, 32
    mul v2.4s, v0.4s, v1.4s
    STORE

// The 64-bit-vector forms, where only the low half of the destination is written.
// compare: x0 x1
case_mul_8b:
    LOADQ 0, 16, 32
    mul v2.8b, v0.8b, v1.8b
    STORE

// compare: x0 x1
case_mul_4h:
    LOADQ 0, 16, 32
    mul v2.4h, v0.4h, v1.4h
    STORE

// MLA adds the product to the destination's own lanes, MLS subtracts it.
// compare: x0 x1
case_mla_h:
    LOADQ 0, 16, 32
    mla v2.8h, v0.8h, v1.8h
    STORE

// compare: x0 x1
case_mla_s:
    LOADQ 0, 16, 32
    mla v2.4s, v0.4s, v1.4s
    STORE

// compare: x0 x1
case_mla_4h:
    LOADQ 0, 16, 32
    mla v2.4h, v0.4h, v1.4h
    STORE

// compare: x0 x1
case_mls_h:
    LOADQ 0, 16, 32
    mls v2.8h, v0.8h, v1.8h
    STORE

// compare: x0 x1
case_mls_s:
    LOADQ 0, 16, 32
    mls v2.4s, v0.4s, v1.4s
    STORE

// compare: x0 x1
case_mls_4s:
    LOADQ 0, 16, 32
    mls v2.4s, v0.4s, v1.4s
    STORE

    .align 3
in:
    AA_DATA b5j_1
    .quad 0xffffffffffffffff   // 0: every lane all ones, so every product wraps
    AA_DATA_END b5j_1
    AA_DATA b5j_2
    .quad 0x0000000100000002   // 8
    AA_DATA_END b5j_2
    AA_DATA b5j_3
    .quad 0xffffffffffffffff   // 16: the second operand, also all ones
    AA_DATA_END b5j_3
    AA_DATA b5j_4
    .quad 0x0000000300000004   // 24
    AA_DATA_END b5j_4
    AA_DATA b5j_5
    .quad 0x0000000000000005   // 32: the destination for MLA and MLS
    AA_DATA_END b5j_5
    AA_DATA b5j_6
    .quad 0x0000000000000006   // 40
    AA_DATA_END b5j_6

vec:
    AA_DATA b5j_7
    .space 64
    AA_DATA_END b5j_7
