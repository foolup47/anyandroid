/* Calls a symbol this shim does not implement, so the trap is exercised rather than assumed: the call must print
   its own name and the address that called it and stop, not return a value.

   The shim is loaded with dlopen and reached with dlsym, which is how a guest reaches it: linking this fixture
   against the shim would bind the fixture's own stdio symbols to the shim's data objects and the fixture would be
   measuring that instead of the trap. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <unistd.h>

static void say(const char *s) {
    unsigned long n = 0;
    while (s[n]) n++;
    (void)write(2, s, n);
}

int main(int argc, char **argv) {
    const char *shim = argc > 1 ? argv[1] : "target/debug/libanyandroid_shim.so";
    void *h = dlopen(shim, RTLD_NOW);
    if (!h) { say("trap: the shim did not load\n"); return 1; }
    void *(*open_fn)(void *, const char *, int) = (void *(*)(void *, const char *, int))dlsym(h, "AAssetManager_open");
    if (!open_fn) { say("trap: the shim exports no bionic-only name to trap\n"); return 1; }
    say("trap: about to call AAssetManager_open, which the host cannot answer and this shim does not implement\n");
    open_fn(0, "x", 0);
    say("trap: AAssetManager_open returned, so the trap is not a trap\n");
    return 0;
}
