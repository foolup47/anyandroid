// The control: two threads with a load-exclusive and a store-exclusive pair on addresses 128 bytes apart, in
// different 128-byte blocks, so neither can affect the other's reservation for any reservation granule up to 64
// bytes (docs/DECISIONS.md entry 238). The granule is implementation-defined and the architecture allows one as
// large as a page, which two addresses in one page could share; this fixture's image is one page, so the control
// is stated for granules up to 64 bytes and no further. Each counter is incremented once and each store
// succeeds, which is what hardware would do as well.

    .text
    .align 4
thread_body:
    mov x9, #0x1000
    and x11, x10, #0xff
    lsl x11, x11, #7
    add x9, x9, x11
    ldxr w1, [x9]
    add w1, w1, #1
    stxr w2, w1, [x9]
    mov x0, x2
    ldr w3, [x9]
    b   stop_point

stop_point:
    b   stop_point
