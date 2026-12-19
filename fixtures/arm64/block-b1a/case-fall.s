// The first translated case (docs/DECISIONS.md entry 621): the shapes the histogram says dominate the
// benchmark body - adrp into a read-only page, add immediate, two loads, data-processing register, a store,
// a compare and a conditional branch at the end - written as source so the bytes below are an assembler's
// and not mine.
//
// This is the fallthrough case: x4 = 0x10 + 0x01 = 0x11, x5 = 0x11 ^ 0x10 = 0x01, x6 = 0x01 & 0x01 = 0x01, so the
// compare is equal and `b.ne fail` is not taken, leaving x7 = x4 + 1. Its sibling case.s runs the same code with data
// that makes the compare unequal, so both outcomes of the branch are compared against the interpreter.
//
// The data sits in the same page as the code, so the adrp and the :lo12: add both resolve to what the
// assembler folded and the extracted bytes need no relocation applied: loaded at 0x1000 the code starts at
// 0x1000 and the data at 0x1040. The page delta here is zero, so this case does not exercise a nonzero adrp
// displacement; the classification row over the benchmark body's own words does (docs/DECISIONS.md entry 621).
        .text
        .global case_start
case_start:
        adrp    x1, data
        add     x1, x1, #64           // the :lo12: addend llvm-readelf prints for this layout, not my arithmetic
        ldr     x2, [x1]
        ldr     x3, [x1, #8]
        add     x4, x2, x3
        eor     x5, x4, x2
        and     x6, x5, x3
        str     x6, [x1, #16]
        cmp     x6, x5
        b.ne    fail
        add     x7, x4, #1
        ret
fail:
        add     x7, x4, #2
        ret
        .balign 64
data:
        .quad   0x0000000000000010
        .quad   0x0000000000000001
        .quad   0
