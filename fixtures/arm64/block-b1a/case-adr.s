// The adr case (docs/DECISIONS.md entry 654): `adr` puts the pc plus a signed 21-bit byte offset into a register, which is
// the form that was the first refusal in two thirds of the pair's corpus (entry 652). The data sits in the same page as the
// code so the assembler folds the displacement into the instruction and the extracted bytes need no relocation; the case
// loads, adds and stores through the register the adr produced, so a wrong target shows as a wrong loaded value rather
// than only as a wrong register.
        .text
        .global case_start
case_start:
        adr     x1, data
        ldr     x2, [x1]
        add     x3, x2, #1
        str     x3, [x1, #8]
        ret
        .align 3
data:
        .quad 0x1122334455667788
// The eight-input table the interpreter runner and the oracle both read, so the case's golden can be taken from the
// interpreter and checked against unicorn rather than asserted (docs/DECISIONS.md entry 654).
in:
        .quad 0, 0, 0, 0, 0, 0, 0, 0
