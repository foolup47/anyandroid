// The vector case (docs/DECISIONS.md entry 668): what the six new forms mean, not what a number says. `ldr q0, [x9]` must
// put all sixteen bytes in v0, high half included; `ldr d1, [x9, #16]` must put eight bytes in v1's low half and zero the
// high half; `fmov x5, d0` must move exactly the low eight bytes out; `fmov d2, x5` must put them back with the high half
// zeroed; `str q0, [x9, #64]` must write all sixteen bytes of the load, high half included and `str d1, [x9, #80]` eight. The stores land at 0x1060 and 0x1070,
// away from the stack pointer's page at 0x1040, so a wrong address or a wrong width shows in memory rather than being
// overwritten.
        .text
        .global case_start
case_start:
        adr     x9, vecdata
        ldr     q0, [x9]
        ldr     d1, [x9, #16]
        fmov    x5, d0
        fmov    d2, x5
        str     q0, [x9, #64]
        str     d1, [x9, #80]
        ret
        .align 4
vecdata:
        .quad   0x1122334455667788
        .quad   0x99aabbccddeeff00
        .quad   0x0123456789abcdef
in:
        .quad   0, 0, 0, 0, 0, 0, 0, 0
