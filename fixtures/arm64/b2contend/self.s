// One thread that clears its own monitor: a load-exclusive, then a plain store to the same address, then the
// store-exclusive (docs/DECISIONS.md entry 237). The plain store is what clears the monitor in this model, so the
// store-exclusive must fail with status one and the counter must hold the plain store's value, not the exclusive
// increment. This is the half of the exclusive monitor the model does implement.

    .text
    .align 4
thread_body:
    mov x9, #0x1000
    ldxr w1, [x9]
    add w1, w1, #1
    mov w4, #7
    str w4, [x9]
    stxr w2, w1, [x9]
    mov x0, x2
    ldr w3, [x9]
    b   stop_point

stop_point:
    b   stop_point
