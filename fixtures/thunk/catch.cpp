// The catch frame, on the far side of the thunk: a C++ function compiled with exceptions, so its FDE carries a personality
// pointer and a landing pad and `catch (...)` can accept an exception raised in the guest (docs/DECISIONS.md entry 436).
#include <cstdint>

extern "C" int catch_around(void (*call)(void *), void *arg) {
    try {
        call(arg);
    } catch (...) {
        return 1;
    }
    return 0;
}
