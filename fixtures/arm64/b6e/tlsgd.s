// Rung B6 fixture, fifth slice: the classic TLS general-dynamic pair and __tls_get_addr, written out.
//
// This is not compiler output. This clang emits a TLS descriptor for the global-dynamic model on aarch64 and
// rejects -mtls-dialect=trad, so the classic sequence cannot be produced by it here; the sequence below is the
// one the ABI describes, written by hand so the pair itself can be exercised:
//
//     adrp x0, tls_index        the two-word TLS index: module id, then offset in that module's block
//     add  x0, x0, #:lo12:
//     bl   __tls_get_addr       the resolver returns the variable's address for this thread
//
// The index lives in .text, after the code, so the assembler can resolve the adrp and the add itself; the call
// is the only relocation left, and scripts/arm64-tlsgd.py points it at the harness's resolver.

    .text
    .global _start

_start:
    ret

// x0 in: this thread's value. x0 out: what its own variable holds, plus one.
tlsgd_probe:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    mov x8, x0
    adrp x0, tls_index
    add x0, x0, #:lo12:tls_index
    bl __tls_get_addr
    str x8, [x0]
    ldr x0, [x0]
    add x0, x0, #1
    ldp x29, x30, [sp], #16
    ret

// Where the run is asked to stop: the harness sets the link register here.
stop_point:
    b stop_point

    .align 3
// Module 1, offset 0x18: the variable is 24 bytes into that module's block, so a resolver that ignored the
// offset, or used a different module, would answer with a different address and the run would show it.
tls_index:
    .quad 1
    .quad 0x18
