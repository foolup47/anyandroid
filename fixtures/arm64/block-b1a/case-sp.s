// The stack pointer as a base (docs/DECISIONS.md entry 630): the 269 body instructions whose load or store names register 31
// as its base were refused at 629, and this is the first form of that traffic the builder takes. SP is a slot in the context
// (x[31]) rather than a general register, so the block reads it as a base and never as a zero register, and the case reads
// two words through it, writes one back and reads it again.
        .text
        .global case_start
case_start:
        adrp    x1, data
        add     x1, x1, #64
        ldr     x9, [sp]
        ldr     x10, [sp, #8]
        add     x7, x9, x10
        str     x7, [sp, #16]
        ldr     x8, [sp, #16]
        add     x7, x8, #1
        ret
        .balign 64
data:
        .quad   0x0000000000000002
        .quad   0x00000000000000ff
        .quad   0
        .quad   0
