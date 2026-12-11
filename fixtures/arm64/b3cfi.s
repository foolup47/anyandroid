// Rung B7 fixture, second slice: two frames whose shape the frame-pointer rule does not describe.
//
// `outer` keeps a frame pointer. `inner` does not: it saves the link register at sp+8 and adjusts the stack
// pointer, which is what a leaf function compiled with -O2 does. Walking these frames from the frame pointer
// alone would stop at `inner`, because `inner` writes no frame record. What makes the walk possible is the CFI
// the assembler emits here: `.cfi_def_cfa` and `.cfi_offset` become a real .eh_frame section, and the unwinder
// reads the rule that applies at the program counter it is unwinding from.

    .text

// x0 in: ignored. Returns 0.
inner:
    .cfi_startproc
    // No frame pointer: the CFA is the stack pointer plus 16, and the return address is saved at CFA-8.
    sub sp, sp, #16
    .cfi_def_cfa_offset 16
    str x30, [sp, #8]
    .cfi_offset 30, -8
    mov w0, #0
    ldr x30, [sp, #8]
    add sp, sp, #16
    .cfi_def_cfa_offset 0
    ret
    .cfi_endproc

// x0 in: ignored. Calls `inner` and returns what it returned.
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
