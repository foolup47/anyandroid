// Rung B2 fixture: exclusives, read-modify-write atomics, compare-and-swap, the barriers, and unaligned
// access. Same harness as rung B1: one blob, run twice, registers and flags compared case by case.
//
// What this fixture cannot show, and the entry says so: whether the atomics are atomic under threads. This
// interpreter runs one thread, so the cases here prove the *semantics* of each instruction — the value it
// returns, the value it leaves, and the monitor's behaviour — and the threading half of B2's pass condition
// waits for the rung that introduces threads.

    .include "data-ranges.inc"
    .text
    .global _start

.macro CASE fn
    adr x9, in
    ldp x0, x1, [x9, #0]
    ldp x2, x3, [x9, #16]
    ldp x4, x5, [x9, #32]
    ldp x6, x7, [x9, #48]
    bl \fn
    mrs x10, nzcv
    stp x0, x1, [x12, #0]
    stp x2, x3, [x12, #16]
    stp x4, x5, [x12, #32]
    stp x6, x7, [x12, #48]
    str x10, [x12, #64]
    add x12, x12, #72
.endm

_start:
    adr x12, out
    CASE case_excl_basic
    CASE case_excl_loop
    CASE case_rmw
    CASE case_rmw_minmax
    CASE case_swp
    CASE case_cas
    CASE case_barrier
    CASE case_unaligned

    mov x0, #1
    adr x1, out
    mov x2, #(72 * 8)
    mov x8, #64
    svc #0
    mov x0, #0
    mov x8, #93
    svc #0

// A store-exclusive succeeds while the monitor holds, and fails after a plain store to the same address.
// compare: x1 x2 x4 x5 x7
case_excl_basic:
    adr x9, scratch
    ldxr x1, [x9]
    stxr w2, x3, [x9]
    ldxr x4, [x9]
    str x0, [x9]
    stxr w5, x6, [x9]
    ldr x7, [x9]
    ret

// The retry loop a guest writes around a store-exclusive.
// compare: x1 x2 x3
case_excl_loop:
    adr x9, scratch
    add x9, x9, #8
1:
    ldxr x1, [x9]
    add x1, x1, #1
    stxr w2, x1, [x9]
    cbnz w2, 1b
    ldr x3, [x9]
    ret

// The read-modify-write family: each returns the value it replaced.
// compare: x1 x3 x5 x7
case_rmw:
    adr x9, scratch
    add x9, x9, #16
    str x0, [x9]
    ldadd x1, x2, [x9]
    ldclr x3, x4, [x9]
    ldeor x5, x6, [x9]
    ldset x7, x8, [x9]
    ret

// Signed and unsigned min and max.
// compare: x1 x3 x5 x7
case_rmw_minmax:
    adr x9, scratch
    add x9, x9, #24
    str x0, [x9]
    ldsmax x1, x2, [x9]
    ldsmin x3, x4, [x9]
    ldumax x5, x6, [x9]
    ldumin x7, x8, [x9]
    ret

// Swap returns the old value and leaves the new one.
// compare: x1 x3 x4 x6
case_swp:
    adr x9, scratch
    add x9, x9, #32
    str x0, [x9]
    swp x1, x2, [x9]
    ldr x3, [x9]
    swp w4, w5, [x9]
    ldr w6, [x9]
    ret

// Compare-and-swap: one that matches and one that does not.
// compare: x1 x2 x3 x5 x6 x7
case_cas:
    adr x9, scratch
    add x9, x9, #40
    str x0, [x9]
    mov x1, x0
    mov x2, x4
    cas x1, x2, [x9]
    ldr x3, [x9]
    mov x5, #0
    mov x6, x7
    cas x5, x6, [x9]
    ldr x7, [x9]
    ret

// Acquire, release and the barriers, with the values they order.
// compare: x1 x3
case_barrier:
    adr x9, scratch
    add x9, x9, #48
    stlr x0, [x9]
    dmb ish
    ldar x1, [x9]
    dsb sy
    isb
    stlr w2, [x9]
    ldar w3, [x9]
    ret

// Unaligned access at every width.
// compare: x1 x3 x5 x6
case_unaligned:
    adr x9, scratch
    add x9, x9, #57
    str x0, [x9]
    ldr x1, [x9]
    str w2, [x9, #9]
    ldr w3, [x9, #9]
    strh w4, [x9, #13]
    ldrh w5, [x9, #13]
    ldrb w6, [x9, #3]
    ret

    .align 3
in:
    AA_DATA b2_1
    .quad 0x0123456789abcdef
    AA_DATA_END b2_1
    AA_DATA b2_2
    .quad 0xffffffffffffffff
    AA_DATA_END b2_2
    AA_DATA b2_3
    .quad 7
    AA_DATA_END b2_3
    AA_DATA b2_4
    .quad 0x8000000000000000
    AA_DATA_END b2_4
    AA_DATA b2_5
    .quad 3
    AA_DATA_END b2_5
    AA_DATA b2_6
    .quad 0x00000000ffffffff
    AA_DATA_END b2_6
    AA_DATA b2_7
    .quad 0x000000007fffffff
    AA_DATA_END b2_7
    AA_DATA b2_8
    .quad 0xdeadbeefcafebabe
    AA_DATA_END b2_8

out:
    AA_DATA b2_9
    .space 576
    AA_DATA_END b2_9

scratch:
    AA_DATA b2_10
    .space 256
    AA_DATA_END b2_10
