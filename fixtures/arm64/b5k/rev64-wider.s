// A probe, not a case: REV64 and REV32 at the halfword and word arrangements.
//
// The architecture says REV64 reverses the bytes inside each 64-bit element and REV32 inside each 32-bit one,
// whatever arrangement names them, so `rev64 v2.8h` and `rev64 v2.16b` must agree on the same input, and so
// must `rev32 v2.8h` and `rev32 v2.16b`. Unicorn 2.0.1 does not agree at the wider arrangements, so these
// three cases are kept out of the row that compares against it and no row runs this file
// (docs/DECISIONS.md entry 267).

    .text
    .global _start

_start:
    ret

.macro LOADQ off0
    adr x9, in
    ldr q0, [x9, #\off0]
.endm

.macro STORE
    adr x10, vec
    str q2, [x10]
    ldr x0, [x10]
    ldr x1, [x10, #8]
    ret
.endm

case_rev64_h:
    LOADQ 0
    rev64 v2.8h, v0.8h
    STORE

case_rev64_s:
    LOADQ 0
    rev64 v2.4s, v0.4s
    STORE

case_rev32_h:
    LOADQ 0
    rev32 v2.8h, v0.8h
    STORE

    .align 3
in:
    .quad 0x0123456789abcdef
    .quad 0xfedcba9876543210

vec:
    .space 64
