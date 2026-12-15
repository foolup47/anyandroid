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

/* The other direction: our code calls this, with the Windows convention on the host side and this System V side as the
 * callee. It records every argument it received, so the host can compare what it placed in each position with what the
 * guest's own frame held (docs/DECISIONS.md entry 430). */
static u64 seen[8];

__attribute__((visibility("default"))) u64 guest_measure(u64 a1, u64 a2, u64 a3, u64 a4, u64 a5, u64 a6, f64 f1,
                                                        f64 f2) {
    u64 fold = 0;
    seen[0] = a1;
    seen[1] = a2;
    seen[2] = a3;
    seen[3] = a4;
    seen[4] = a5;
    seen[5] = a6;
    seen[6] = *(u64 *)&f1;
    seen[7] = *(u64 *)&f2;
    for (unsigned i = 0; i < 6; i++) {
        fold = (fold << 11 | fold >> 53) ^ (seen[i] + i);
    }
    return fold;
}

__attribute__((visibility("default"))) u64 guest_seen(unsigned which) {
    return which < 8 ? seen[which] : 0;
}

/* The variadic half of the split: on System V the caller has to say how many vector registers it used (al), and on the
 * Windows side it has to fill the register save area as well. A fixed-arity call needs neither, which is the difference
 * this measures (docs/DECISIONS.md entry 431). */
#include <stdarg.h>

__attribute__((visibility("default"))) u64 guest_vsum(unsigned count, ...) {
    va_list ap;
    va_start(ap, count);
    u64 sum = 0;
    for (unsigned i = 0; i < count; i++) {
        sum += va_arg(ap, u64);
    }
    double d = va_arg(ap, double);
    sum += (u64)d;
    va_end(ap);
    return sum;
}

/* A guest frame that asks the host to walk the stack while it is on it: the walk starts in a host function called
 * through the thunk, so a walk that crosses the thunk has to name the thunk and this frame (docs/DECISIONS.md entry
 * 432). */
typedef u64 (*walk_fn)(void);

__attribute__((visibility("default"))) u64 guest_walk(walk_fn walk) {
    return walk();
}
