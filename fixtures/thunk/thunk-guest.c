/* A guest that calls back into the host through a function pointer, with a distinct sentinel in every argument.
 *
 * A4's thunk sits between two calling conventions, so a call that merely returns the right number proves nothing about
 * which register carried what. This guest puts a different sentinel in every integer argument position and a different
 * value in every float position, so a swap anywhere shows up as a wrong value in a named parameter rather than as a
 * plausible number or a crash (docs/DECISIONS.md entry 425).
 *
 * Built on the host that runs it, with no imports:
 *   clang --target=x86_64-unknown-linux-gnu -nostdlib -shared -fPIC
 */
typedef unsigned long long u64;
typedef double f64;

typedef u64 (*host_fn)(u64, u64, u64, u64, u64, u64, f64, f64);

__attribute__((visibility("default"))) u64 guest_call(host_fn fn) {
    return fn(0x1111111111111111ULL, 0x2222222222222222ULL, 0x3333333333333333ULL,
              0x4444444444444444ULL, 0x5555555555555555ULL, 0x6666666666666666ULL, 1.5, 2.5);
}

/* What the guest itself sees in its own frame, so the host's side can be compared with the guest's. */
__attribute__((visibility("default"))) u64 guest_sentinel(unsigned which) {
    switch (which) {
        case 1: return 0x1111111111111111ULL;
        case 2: return 0x2222222222222222ULL;
        case 3: return 0x3333333333333333ULL;
        case 4: return 0x4444444444444444ULL;
        case 5: return 0x5555555555555555ULL;
        case 6: return 0x6666666666666666ULL;
        default: return 0;
    }
}
