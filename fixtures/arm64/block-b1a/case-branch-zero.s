// The branch family's taken path, in the object's own shape (docs/DECISIONS.md entry 657): a non-leaf function that saves
// x30, calls a stub, restores x30 and returns, with a `cbz` on a zero register that must skip the two instructions after
// it. The stub stores the x30 it was entered with into slot2, so the call's return address is a value the case can check
// rather than an inference from the register file. The stub returns with `b cont` and not with `ret`: the runner stops
// when the pc points at a `ret`, so a `ret` inside the stub would end the run instead of returning from the call.
        .text
        .global case_start
case_start:
        adrp    x9, data
        add     x9, x9, #0x60
        str     x30, [x9]
        bl      stub
cont:
        ldr     x30, [x9]
        cbz     x2, skip
        add     x3, x9, #99
        add     x4, x9, #98
skip:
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
