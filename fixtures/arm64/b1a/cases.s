// Rung B1 fixture, bundle B1a: the integer data-processing and branch groups of docs/PLAN-M6.md
// section 4. One blob, run twice: once under qemu-aarch64 and once under this crate's interpreter,
// at the same addresses, so the comparison is of results and not of two builds.
//
// Every case is a function that takes its inputs in x0..x7 and returns with the flags it left, and
// every case touches only x0..x7, so a case cannot depend on what another case did.
//
// The program writes the eight registers and the condition flags of each case to stdout as 72
// little-endian bytes, which is the whole of the oracle's output: no libc, no formatting, nothing
// that could differ between the two runners except the arithmetic.

    .text
    .global _start

// Load the inputs, call the case, capture x0..x7 and nzcv, advance the output pointer.
.macro CASE fn
    adr x9, in
    ldp x0, x1, [x9, #0]
    ldp x2, x3, [x9, #16]
    ldp x4, x5, [x9, #32]
    ldp x6, x7, [x9, #48]
    bl \fn
    mrs x10, nzcv
    stp x0, x1, [x12, #0]
    stp x2, x3, [x12, #16]
    stp x4, x5, [x12, #32]
    stp x6, x7, [x12, #48]
    str x10, [x12, #64]
    add x12, x12, #72
.endm


_start:
    adr x12, out
    CASE case_add_imm
    CASE case_logic_imm
    CASE case_shift_reg
    CASE case_mul_div
    CASE case_cond
    CASE case_branch
    CASE case_movwide
    CASE case_tbz

    // write(1, out, 576)
    mov x0, #1
    adr x1, out
    mov x2, #576
    mov x8, #64
    svc #0

    // exit(0)
    mov x0, #0
    mov x8, #93
    svc #0


// add/subtract immediate, with and without flags, including the shifted imm12 form.
case_add_imm:
    mov x1, #0x123
    add x2, x0, #0x456
    subs x3, x2, #0x23
    add x4, x3, #0xfff, lsl #12
    adds x5, x1, #1
    ret

// logical immediate: and, orr, eor, ands, over masks that exercise the bitmask decoder.
case_logic_imm:
    and x1, x0, #0xff
    orr x2, x0, #0xf0f0f0f0f0f0f0f0
    eor x3, x2, #0xffff0000ffff0000
    ands x4, x3, #0x8000000000000001
    and x5, x0, #0x3
    ret

// shifts: the immediate forms (UBFM and SBFM aliases) and the register forms.
case_shift_reg:
    lsl x1, x0, #4
    lsr x2, x1, #8
    asr x3, x0, #16
    lslv x4, x0, x5
    lsrv x5, x0, x6
    asrv x6, x0, x7
    ret

// multiply and divide, including the accumulate forms and the sign of SDIV.
case_mul_div:
    mul x1, x0, x2
    madd x3, x0, x2, x4
    msub x5, x0, x2, x4
    udiv x6, x0, x2
    sdiv x7, x0, x2
    ret

// conditional select in all four forms, and the CSET alias.
case_cond:
    cmp x0, x2
    csel x1, x0, x2, gt
    csinc x3, x2, x0, eq
    cset x4, ne
    csneg x5, x0, x2, lt
    ret

// a loop: add, compare, conditional branch, unconditional branch.
case_branch:
    mov x1, #0
    mov x2, #0
1:
    add x1, x1, x2
    add x2, x2, #1
    cmp x2, #10
    b.lt 1b
    ret

// move wide: MOVZ, MOVK into the same register, MOVN, and a 48-bit shift.
case_movwide:
    movz x1, #0x1234
    movk x1, #0xabcd, lsl #16
    movn x2, #0
    movz x3, #0xffff, lsl #48
    ret

// test bit and branch, both polarities, and the bit-63 form that needs the b5 bit.
case_tbz:
    tbnz x0, #63, 1f
    mov x1, #1
    b 2f
1:
    mov x1, #2
2:
    tbz x0, #0, 3f
    mov x2, #3
3:
    ret

    .align 3
in:
    .quad 0x0123456789abcdef
    .quad 0xffffffffffffffff
    .quad 7
    .quad 0x8000000000000000
    .quad 3
    .quad 0x00000000ffffffff
    .quad 0x000000007fffffff
    .quad 0xdeadbeefcafebabe

out:
    .space 576
