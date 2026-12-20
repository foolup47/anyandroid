// `cbz x31` is a legal encoding and register 31 is XZR here, so the branch is always taken (docs/DECISIONS.md entry 658).
// The case is four words: the branch, the fall-through that adds 99 to x0, the taken target that adds 7 to x1, and a `ret`.
// It exists because the builder accepted 0xb400005f and compared the stack pointer instead of zero, which the pair reported
// as `x0: interpreter 0x0, translated 0x63` before the accessor was fixed.
        .text
        .global case_start
case_start:
        cbz     x31, taken
        add     x0, x9, #99
taken:
        add     x1, x9, #7
        ret
