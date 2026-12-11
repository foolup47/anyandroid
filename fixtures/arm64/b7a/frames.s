// Rung B7 fixture, first slice: a frame chain to unwind, with no unwinder involved.
//
// Five nested frames, each with the standard AArch64 frame record: the caller's frame pointer and the return
// address, saved as a pair at the top of the frame, with x29 pointing at that pair. The innermost frame stores
// its own frame pointer in `saved_fp` and returns normally, so the walk afterwards starts from a value the guest
// produced rather than from one the harness invented.
//
// What the walk recovers, per frame: the return address at [fp+8] and the stack pointer the frame was entered
// with, which is fp+16. The addresses are the instructions after each `bl`, so they are fixed by this file:
// every function here is stp, mov, bl, ldp, ret, which puts the return address at its own start plus 0xc.

    .text

entry:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl f0
    ldp x29, x30, [sp], #16
    ret

f0:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl f1
    ldp x29, x30, [sp], #16
    ret

f1:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl f2
    ldp x29, x30, [sp], #16
    ret

f2:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl f3
    ldp x29, x30, [sp], #16
    ret

f3:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    adrp x9, saved_fp
    add x9, x9, #:lo12:saved_fp
    str x29, [x9]
    ldp x29, x30, [sp], #16
    ret

// Where the run is asked to stop: the harness sets the link register here.
stop_point:
    b stop_point

    .align 3
saved_fp:
    .quad 0
