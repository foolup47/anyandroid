// Rung B6 fixture, seventh slice: a call that crosses a thunk.
//
// `probe` calls `thunk_call`, which is not guest code: it is an address the harness services, standing in for
// the boundary between guest code and host code. The harness answers by calling back into guest code (`callee`),
// waiting for that nested call to return, and then letting `probe` continue after its call. So one call crosses
// the boundary twice: guest to host at `thunk_call`, and host to guest at `callee`, and the answer travels back
// through both.
//
// The arithmetic makes a wrong return path visible: `probe` returns the callee's answer plus the seed it kept in
// x9, so a resume at the wrong address, or a nested call that did not come back, changes the result or never
// reaches the stop point.

    .text

// Guest code the host calls back into: returns its argument plus one.
callee:
    add x0, x0, #1
    ret

// x0 in: the seed. x0 out: (seed + 101) when the thunk answered with 100 and the callee added one.
probe:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    mov x9, x0
    bl thunk_call
    add x0, x0, x9
    ldp x29, x30, [sp], #16
    ret

// The address the harness services: it never contains guest code.
thunk_call:
    b thunk_call

// Where the run is asked to stop: the harness sets the link register here.
stop_point:
    b stop_point
