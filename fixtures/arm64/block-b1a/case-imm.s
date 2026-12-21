// The vector-immediate and lane-broadcast case (docs/DECISIONS.md entry 675): `movi` in two element widths and a shift,
// `mvni` as its complement, and `dup` from a general register. The forms are chosen so a wrong lane pattern shows per
// lane: `movi v0.4s, #0xff, lsl #8` puts 0x0000ff00 in each of four 32-bit lanes, `movi v1.8h, #0x1f` puts 0x001f in each
// of eight 16-bit lanes, `mvni v2.4s, #0xff` puts 0xffffff00 in each lane, and `dup v3.4s, w5` broadcasts w5's low word. The
// 64-bit `movi` form is not here: the interpreter leaves it at zero, so the translator refuses it and the pair agrees by
// refusing rather than by one side being right (docs/DECISIONS.md entry 675).
        .text
        .global case_start
case_start:
        mov     w5, #0x1234
        movi    v0.4s, #0xff, lsl #8
        movi    v1.8h, #0x1f
        mvni    v2.4s, #0xff
        dup     v3.4s, w5
        ret
in:
        .quad   0, 0, 0, 0, 0, 0, 0, 0
