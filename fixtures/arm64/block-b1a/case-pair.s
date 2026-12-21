// The pair case (docs/DECISIONS.md entry 672): `ldp` and `stp` in the unsigned-offset shape, integer and SIMD. The two
// directions are distinguishable by construction: the loads read a source block at 0x1100 that the stores never write, and
// the stores write at 0x1200 and 0x1240, so a case whose load and store are swapped leaves 0x1200 empty and 0x1100
// unchanged rather than producing the same bytes twice. The SIMD half lands in v2 and v3 (not in x registers), and the
// integer half in x1 and x2, so an arm that moved the wrong file shows in the assertions rather than only in the count.
        .text
        .global case_start
case_start:
        adr     x9, src
        ldp     x1, x2, [x9]
        ldp     q2, q3, [x9, #16]
        adr     x10, dst
        stp     x1, x2, [x10]
        stp     q2, q3, [x10, #32]
        ret
        .align 4
src:
        .quad   0x1111111111111111
        .quad   0x2222222222222222
        .quad   0x3333333333333333
        .quad   0x4444444444444444
        .quad   0x5555555555555555
        .quad   0x6666666666666666
dst:
        .quad   0, 0, 0, 0, 0, 0, 0, 0
in:
        .quad   0, 0, 0, 0, 0, 0, 0, 0
