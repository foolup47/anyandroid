// The memory guard's four cases: the two that must succeed and the two that must fault, at the exact edge of the region.
//
// The region here is the image itself - the guest's address space is the bytes of this file, base 0 and length
// `len(cases.text)` - so a case can name its edge without inventing a number: `guard_end` is the last label in the file and
// therefore sits at the length. That is what makes these cases test the translator's check rather than the fixture's
// arithmetic (docs/DECISIONS.md entry 679).

    .include "data-ranges.inc"
    .text
    .global _start

_start:
    ret

// The last eight bytes of the region: in bounds, and it must run.
// compare: x0 x1
// The offset goes through a register here, which is `sub_reg`; `case_guard_below_base_imm` below takes the same edge with
// `sub_imm` now that the table carries it (docs/DECISIONS.md entries 687 and 689).
case_guard_end_ok:
    adr x10, guard_end
    mov x11, #8
    sub x10, x10, x11
    ldr x0, [x10]
    mov x1, #1
    ret

// One byte past the last one: out of bounds, and it must fault.
// compare: x0 x1
case_guard_past_end:
    adr x10, guard_end
    ldr x0, [x10]
    mov x1, #2
    ret

// Starts inside the region and ends past it: the case an off-by-size check gets wrong, because the first byte is legal.
// compare: x0 x1
case_guard_crosses_end:
    adr x10, guard_end
    mov x11, #4
    sub x10, x10, x11
    ldr x0, [x10]
    mov x1, #3
    ret

// Below the base: 0 - 8 wraps to the top of the address space, which is the address a negative offset produces and the one
// a guard page after the region would not catch.
// compare: x0 x1
case_guard_below_base:
    mov x10, #0
    mov x11, #8
    sub x10, x10, x11
    ldr x0, [x10]
    mov x1, #4
    ret

// Below the base, with the immediate form: `sub x10, x10, #0x400` from `guard_end`, which is the instruction every function
// prologue uses and which the table refused until entry 687. The region is shorter than 0x400, so the address is below base
// and the load must fault in both engines rather than wrap.
// compare: x0 x1
case_guard_below_base_imm:
    adr x10, guard_end
    sub x10, x10, #0x400
    ldr x0, [x10]
    mov x1, #5
    ret

// The faulting instruction is the one that would have written x5, and x5 is set before it: the pair compares the state at
// the fault, so this case separates "everything before the fault applied" from "the faulting instruction applied too".
// Both engines must leave x5 at 0x77 - a handler in 680 resumes from this state, and a translator that had performed the
// load before noticing would hand it a value the guest never computed (docs/DECISIONS.md entry 679).
// compare: x0 x1 x5
case_guard_state_before_fault:
    mov x5, #0x77
    adr x10, guard_end
    ldr x5, [x10]
    ret

    // The pair's input table and the guard words are data inside .text, so they are declared as data ranges: a row that
    // treats every word of .text as an encoding would otherwise read these constants as refused instructions
    // (docs/DECISIONS.md entry 300).
    .balign 8
    AA_DATA guard_in
in:
    .quad 0, 0, 0, 0, 0, 0, 0, 0
    AA_DATA_END guard_in

    .balign 8
    AA_DATA guard_words
guard_data:
    .quad 0x1122334455667788
    .quad 0x99aabbccddeeff00
guard_end:
    AA_DATA_END guard_words
