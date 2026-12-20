// The forms the builder covered without a case (docs/DECISIONS.md entry 627): `sub` shifted register, `orr` shifted
// register, the compare against a constant, and an unconditional `b`. The coverage row found them by reading the builder's
// own list, which is the point of the row: a form that enters without a case is a claim, not a translation.
        .text
        .global case_start
case_start:
        adrp    x1, data
        add     x1, x1, #64
        ldr     x2, [x1]
        orr     x3, x2, x2, lsl #4
        sub     x4, x3, x2
        cmp     x4, #1
        b.ne    fail
        b       done
fail:
        add     x7, x4, #2
        ret
done:
        add     x7, x4, #1
        ret
        .balign 64
data:
        .quad   0x0000000000000021
