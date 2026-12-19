// The 32-bit load and store case (docs/DECISIONS.md entry 625): `ldr w` and `str w` are what the DES body uses for its
// round keys, and a 32-bit load zero-extends into the 64-bit register the way `mov r32, [addr]` does. This case stores a
// 32-bit word and reads it back as 64 bits, so a translator that wrote eight bytes or that failed to zero-extend
// disagrees with the interpreter on x5 and on the stored word.
        .text
        .global case_start
case_start:
        adrp    x1, data
        add     x1, x1, #64
        ldr     w2, [x1]
        ldr     w3, [x1, #4]
        add     x4, x2, x3
        str     w4, [x1, #8]
        ldr     w5, [x1, #8]
        cmp     x5, x4
        b.ne    fail
        add     x7, x5, #1
        ret
fail:
        add     x7, x5, #2
        ret
        .balign 64
data:
        .word   5
        .word   7
        .word   0
        .word   0xbeef           // the sentinel the 32-bit store must leave alone: an eight-byte store clears it
