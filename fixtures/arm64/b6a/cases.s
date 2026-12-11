// Rung B6 fixture, first slice: the thread pointer, and two guest threads over one memory image.
//
// One body runs as every thread. It reads TPIDR_EL0, writes its own argument into the two words of its own
// TLS block, reads them back, reads a third word the host seeded for that thread alone, and reports the
// difference between TPIDRRO_EL0 and TPIDR_EL0. The harness gives each thread a different thread pointer and
// a different argument, so a body that ignored TPIDR_EL0 and used one fixed address would report the same
// block twice and the two threads would overwrite each other.

    .text
    .global _start

_start:
    ret

// x10 in: this thread's value. x0..x3 out: what its own block holds.
thread_body:
    mrs x9, tpidr_el0
    str x10, [x9, #0]
    str x10, [x9, #8]
    ldr x0, [x9, #0]
    ldr x1, [x9, #8]
    ldr x2, [x9, #0x10]
    mrs x12, tpidrro_el0
    sub x3, x12, x9
    ret

// Where every thread is asked to stop: the harness sets the link register here, so the body's `ret` lands on
// this address and the harness sees the thread finish rather than run off the end.
stop_point:
    b stop_point
