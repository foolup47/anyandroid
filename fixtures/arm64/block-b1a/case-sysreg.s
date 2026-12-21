// The system-register case (docs/DECISIONS.md entry 673): `msr` writes a system register and `mrs` reads it back into a
// general register, which is the only way a system register can show in the lanes the pair compares. Each pair is its own
// round trip, so a `msr` that wrote nothing and an `mrs` that read nothing both fail: x3 must equal x1, x4 must equal x2, and
// x6 must be the flags written into NZCV, and x8 must be zero because TPIDRRO_EL0 is read-only and nothing wrote it. The four values are distinct so a case that swapped two registers cannot pass.
        .text
        .global case_start
case_start:
        adr     x9, vals
        ldp     x1, x2, [x9]
        msr     tpidr_el0, x1
        mrs     x3, tpidr_el0
        msr     fpcr, x2
        mrs     x4, fpcr
        msr     fpsr, x2
        mrs     x7, fpsr
        mov     x5, #0x30000000
        mrs     x8, tpidrro_el0
        msr     nzcv, x5
        mrs     x6, nzcv
        ret
        .align 3
vals:
        .quad   0x0123456789abcdef
        .quad   0x0000000000c00000
in:
        .quad   0, 0, 0, 0, 0, 0, 0, 0
