// Rung B5 fixture, eleventh slice: the permutes the earlier slices left - the byte, halfword and word
// reversals, and the byte extract that takes a window across two registers.
//
// The interleaves and the transposes (ZIP, UZP, TRN) are already implemented and compared in b1a, so they are
// not repeated here. What is left of the family is REV16, REV32, REV64 and EXT, and each case puts a distinct
// pattern in both sources so a wrong lane order cannot come out looking right.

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

// REV64 reverses the bytes inside each 64-bit element. Only the byte arrangements are here: the oracle
// disagrees with the architecture at the wider arrangements, and fixtures/arm64/b5k/rev64-wider.s holds that
// disagreement as a probe rather than as a case (docs/DECISIONS.md entry 267).
// compare: x0 x1
case_rev64_b:
    LOADQ 0, 16, 32
    rev64 v2.16b, v0.16b
    STORE

// REV32 reverses the bytes inside each 32-bit element, and REV16 inside each 16-bit element. Only the byte
// arrangement of REV32 is here, for the same reason as REV64's.
// compare: x0 x1
case_rev32_b:
    LOADQ 0, 16, 32
    rev32 v2.16b, v0.16b
    STORE

// compare: x0 x1
case_rev16_b:
    LOADQ 0, 16, 32
    rev16 v2.16b, v0.16b
    STORE

// The 64-bit-vector forms, where only the low half of the destination is written.
// compare: x0 x1
case_rev64_8b:
    LOADQ 0, 16, 32
    rev64 v2.8b, v0.8b
    STORE

// compare: x0 x1
case_rev16_8b:
    LOADQ 0, 16, 32
    rev16 v2.8b, v0.8b
    STORE

// EXT takes a window of the destination's length starting at a byte offset in the concatenation of the two
// sources, so an offset that crosses the boundary is the case that matters.
// compare: x0 x1
case_ext_b:
    LOADQ 0, 16, 32
    ext v2.16b, v0.16b, v1.16b, #5
    STORE

// compare: x0 x1
case_ext_boundary:
    LOADQ 0, 16, 32
    ext v2.16b, v0.16b, v1.16b, #15
    STORE

// compare: x0 x1
case_ext_8b:
    LOADQ 0, 16, 32
    ext v2.8b, v0.8b, v1.8b, #3
    STORE

    .align 3
in:
    AA_DATA b5k_1
    .quad 0x0123456789abcdef   // 0
    AA_DATA_END b5k_1
    AA_DATA b5k_2
    .quad 0xfedcba9876543210   // 8
    AA_DATA_END b5k_2
    AA_DATA b5k_3
    .quad 0x0f1e2d3c4b5a6978   // 16
    AA_DATA_END b5k_3
    AA_DATA b5k_4
    .quad 0x8796a5b4c3d2e1f0   // 24
    AA_DATA_END b5k_4
    AA_DATA b5k_5
    .quad 0x1122334455667788   // 32: the destination, so a partial write is visible
    AA_DATA_END b5k_5
    AA_DATA b5k_6
    .quad 0x99aabbccddeeff00   // 40
    AA_DATA_END b5k_6

vec:
    AA_DATA b5k_7
    .space 64
    AA_DATA_END b5k_7
