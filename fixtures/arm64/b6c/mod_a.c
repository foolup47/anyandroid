// Rung B6 fixture, third slice, module A: one `__thread` variable reached through the descriptor the compiler
// emits for the global-dynamic model. Compiled on its own, so it is its own module and needs its own entry in
// the thread's module table; nothing here knows about module B.

__thread long tls_a;

long probe_a(long seed) {
    tls_a = seed;
    return tls_a + 1;
}

// Where a thread is asked to stop: the harness sets the link register here. Local, so the branch leaves no
// relocation behind.
__asm__("stop_a:\n"
        "    b stop_a\n");
