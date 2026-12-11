// Two threads contending for one address with a load-exclusive and a store-exclusive pair (docs/DECISIONS.md
// entry 237). Both threads run this body and the harness interleaves them one instruction at a time, so the two
// loads happen before either store: the interleaving is a schedule, not a race.
//
// The prediction this fixture exists for comes from the model, not from hardware. Both loads read zero, so both
// stores write one: each machine carries its own exclusive monitor, nothing clears one thread's monitor when
// another thread writes the address, and both stores therefore succeed while the increment is lost. The counter
// is 1 and both statuses are 0. A real pair of cores would clear the other core's monitor on the first store, so
// the second store-exclusive would fail with status 1 and the guest would retry; that is not modelled here, and
// the entry says so.

    .text
    .align 4
thread_body:
    mov x9, #0x1000
    ldxr w1, [x9]
    add w1, w1, #1
    stxr w2, w1, [x9]
    mov x0, x2
    ldr w3, [x9]
    b   stop_point

stop_point:
    b   stop_point
