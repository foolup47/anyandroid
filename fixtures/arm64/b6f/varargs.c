// Rung B6 fixture, sixth slice: a variadic call, compiled from C.
//
// Ten arguments is deliberate. The first eight travel in x0..x7 and the rest on the stack, and the callee has to
// spill the register arguments into its register save area before it walks them, so a machine that got either
// half of the ABI wrong reports a different sum. The arguments differ from one another, so a skipped or repeated
// one changes the answer, and the expected sum is arithmetic on the seed that this row writes out itself.

long sumv(long n, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, n);
    long total = 0;
    for (long i = 0; i < n; i++) {
        total += __builtin_va_arg(ap, long);
    }
    __builtin_va_end(ap);
    return total;
}

long probe(long seed) {
    return sumv(10, seed + 1, seed + 2, seed + 3, seed + 4, seed + 5,
                seed + 6, seed + 7, seed + 8, seed + 9, seed + 10);
}

// A filler function, so the stop label below is not at address 0: a runner that is asked to stop at 0 would stop
// before it started.
long filler(long x) {
    return x ^ 0x5a5a;
}

// Where the run is asked to stop: the harness sets the link register to this function's address, so it is
// reached and never entered. It is written last so it lands after the code above, and a runner that was asked
// to stop at address 0 would stop before it started, which the runners refuse.
long stop_point(long x) {
    return x + 0x77;
}
