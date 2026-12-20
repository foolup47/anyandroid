// The HINT space's no-ops, in the object's order (docs/DECISIONS.md entry 665). Each word must execute and change nothing,
// and the case ends in `ret` so the run stops the way every other block-b1a case does. `bti c` is the landing pad a compiler
// puts at a branch target, which is the form libluanti.so carries 135 times.
        .text
        .global case_start
case_start:
        nop
        yield
        bti     c
        paciasp
        autiasp
        add     x7, x9, #1
        ret
