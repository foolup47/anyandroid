// The two forms the body is dense in and the builder could not reach (docs/DECISIONS.md entry 628): the 46 UBFM shifts
// that the body encodes as `lsr`, and the 48 register-offset loads, all of which the body writes as `uxtw` with the scale
// set. Both are here in 32- and 64-bit, and the load reads the offset register's low 32 bits, which is what `uxtw` means.
        .text
        .global case_start
case_start:
        adrp    x1, data
        add     x1, x1, #64
        ldr     w2, [x1]
        ldr     w9, [x1, w2, uxtw #2]
        lsr     w9, w9, #3
        ldr     x9, [x1, x2, lsl #3]
        lsr     x9, x9, #8
        add     x7, x9, #1
        ret
        .balign 64
data:
        .quad   0x0000000000000002
        .quad   0x00000000000000ff
        .quad   0x0000000000000100
