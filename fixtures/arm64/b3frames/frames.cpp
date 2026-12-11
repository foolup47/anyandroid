// A B3 fixture whose nested frames survive compilation.
//
// The census object (fixtures/arm64/b3) is built at -O2, and at -O2 its `inner` and `middle` are inlined into the
// function that catches, so the object does not carry the frames its source writes (docs/DECISIONS.md entry 202).
// This fixture is written so that the object carries them: three external functions, each marked noinline, calling
// one another, with the throw in the innermost and the catch in the outermost.
//
// No includes and no library: an int is thrown and an int is caught, which needs no header, so the object is
// self-contained and the row that builds it needs no C++ runtime.

__attribute__((noinline)) int frames_inner(int n) {
    if (n > 0) throw n;
    return -1;
}

__attribute__((noinline)) int frames_middle(int n) {
    return frames_inner(n);
}

extern "C" __attribute__((noinline)) int frames_outer(int n) {
    try {
        return frames_middle(n);
    } catch (int v) {
        return v * 100 + 7;
    }
}
