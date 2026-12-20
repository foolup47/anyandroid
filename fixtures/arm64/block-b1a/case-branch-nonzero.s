// The branch family's not-taken paths, which the zero case cannot show (docs/DECISIONS.md entry 657): `cbnz` on a
// non-zero register takes its branch, so x5 keeps the value it had, and `cbnz` on a zero register falls through, so x6 is
// written. Same non-leaf shape as the zero case, with slot2 at 0x48 instead of 0x68. The stub returns with `b cont` for
// the reason the zero case states.
        .text
        .global case_start
case_start:
        adrp    x9, data
        add     x9, x9, #0x40
        str     x30, [x9]
        bl      stub
cont:
        ldr     x30, [x9]
        add     x7, x9, #1
        cbnz    x7, t1
        add     x5, x9, #99
t1:
        cbnz    x8, e
        add     x6, x9, #1
e:
        ret
stub:
        str     x30, [x9, #8]
        add     x1, x9, #1
        b       cont
        .balign 64
data:
        .quad   0
        .quad   0
        .quad   0
        .quad   0
        .quad   0
        .quad   0
        .quad   0
        .quad   0
