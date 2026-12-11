// The probe for the shared-reservation question (docs/DECISIONS.md entry 261): thread 0 takes a load-exclusive
// on 0x1000, thread 1 stores to 0x1000 from its own Machine, and then thread 0's store-exclusive runs. Under the
// architecture the store by another processing element clears the reservation, so the store-exclusive must fail
// with status one. This model has one monitor per Machine, so the other Machine's store cannot reach it.
//
// The schedule is the harness's round robin, one instruction per thread per round, so the bodies are padded to
// put thread 1's store in the round between thread 0's load-exclusive and its store-exclusive.
//
// This fixture is NOT in the gate: it asserts behaviour the model does not have, and it stays out until a model
// change would make it pass.

    .text
    .align 4
thread_body:
    mov x9, #0x1000          // round 1, both
    mov w4, #0x99            // round 2, both
    and x11, x10, #0xff      // the thread index is the low byte of the pointer the harness seeds
    cbz x11, t0_path         // round 3: thread 0 branches, thread 1 falls through
    b   t1_path              // round 4, thread 1 only
t0_path:
    nop                      // round 4, thread 0
    ldxr w1, [x9]            // round 5, thread 0: the claim
    str w1, [x9, #16]        // what the claim read, at 0x1010
    stxr w2, w1, [x9]        // round 6, thread 0: the store-exclusive
    str w2, [x9, #8]         // the status, at 0x1008
    mov x0, x2
    ldr w3, [x9]
    b   stop_point
t1_path:
    str w4, [x9]             // round 5, thread 1: the other Machine's store
    b   stop_point

stop_point:
    b   stop_point
