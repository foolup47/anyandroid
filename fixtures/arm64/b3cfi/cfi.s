// B3 groundwork, first slice: two frames the frame-pointer rule cannot walk on its own.
//
// `inner` has no frame pointer. It saves the link register at sp+8 and adjusts the stack pointer, which is what
// a leaf function compiled with optimisation does. A walk that reads [x29] and [x29+8] stops at `inner`, because
// `inner` writes no frame record. What makes the walk possible is the CFI the assembler emits from the
// `.cfi_*` directives below: it becomes a real .eh_frame section, and an unwinder reads the rule that applies at
// the program counter it is unwinding from.
//
// `inner` stores its stack pointer, its link register and its frame pointer in `saved`, so the walk starts from
// the state the guest actually had at the point being unwound rather than from state the harness invented.

    .text

inner:
    .cfi_startproc
    sub sp, sp, #16
    .cfi_def_cfa_offset 16
    str x30, [sp, #8]
    .cfi_offset 30, -8
    adrp x9, saved
    add x9, x9, #:lo12:saved
    mov x10, sp
    stp x10, x30, [x9]          // saved[0] = sp, saved[1] = return address
    str x29, [x9, #16]          // saved[2] = the frame pointer we were entered with
    mov w0, #0
    ldr x30, [sp, #8]
    add sp, sp, #16
    .cfi_def_cfa_offset 0
    ret
    .cfi_endproc

outer:
    .cfi_startproc
    stp x29, x30, [sp, #-16]!
    .cfi_def_cfa_offset 16
    .cfi_offset 29, -16
    .cfi_offset 30, -8
    mov x29, sp
    .cfi_def_cfa_register 29
    bl inner
    ldp x29, x30, [sp], #16
    .cfi_def_cfa 31, 0
    ret
    .cfi_endproc

// Where the run is asked to stop: the harness sets the link register here.
stop_point:
    b stop_point

    .align 3
saved:
    .quad 0
    .quad 0
    .quad 0
