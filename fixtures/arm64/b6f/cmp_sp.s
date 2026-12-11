// Rung B6 fixture, sixth slice, second part: a regression for the flags-writing forms whose destination is
// register 31.
//
// `cmp x0, #1` and `cmn x0, #1` are SUBS and ADDS with Rd = 31 and S = 1, and with S set register 31 is the
// zero register, not the stack pointer: the result is discarded and only the flags are written. This fixture
// keeps the stack pointer in x9, runs the flags forms, and returns the difference between the stack pointer and
// x9, so a machine that wrote the result to the stack pointer returns something other than zero. The `adds`
// with a real destination is there to show the same instruction still writes its result when it has one.

    .text

// x0 in: a value. x0 out: zero when the stack pointer survived, nonzero otherwise.
probe:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    mov x9, sp
    cmp x0, #1
    cmn x0, #1
    cmp x0, x0
    adds x1, x0, #1
    subs x2, x0, #1
    mov x0, sp
    sub x0, x0, x9
    ldp x29, x30, [sp], #16
    ret

// Where the run is asked to stop: the harness sets the link register here.
stop_point:
    b stop_point
