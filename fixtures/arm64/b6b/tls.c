// Rung B6 fixture, second slice: a compiled `__thread` program.
//
// This is our own source, compiled by the same clang the other fixtures are assembled with, and it is the
// program rung B6's acceptance line asks for: `__thread` variables reached through TPIDR_EL0 the way a
// compiler reaches them with the local-exec model, which is `mrs` plus two `add`s whose immediates are the
// variable's offset in the thread's block. Those offsets are left in the object as TPREL relocations, and
// scripts/arm64-tprel.py applies them the way a static linker does before either side runs the bytes.
//
// `pad` and `slots` are here so the probe also uses the stack: the volatile array forces a frame, so a
// thread that ran with a stack pointer another thread was using would report the wrong sum.

__thread long a;
__thread long b;
__thread long c[4];

static long accumulate(long n) {
    volatile long slots[4];
    slots[0] = n;
    slots[1] = n + 1;
    slots[2] = n + 2;
    slots[3] = n + 3;
    return slots[0] + slots[1] + slots[2] + slots[3];
}

long tls_probe(long seed) {
    a = seed;
    b = seed * 3;
    c[seed & 3] = seed ^ 0x5a5a;
    return a + b + c[seed & 3] + accumulate(seed);
}

// Where a thread is asked to stop: the harness sets the link register here. The label is local, so the
// branch to it is resolved by the assembler and leaves no relocation for this to apply.
__asm__("tls_stop:\n"
        "    b tls_stop\n");
