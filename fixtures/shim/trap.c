/* Calls a symbol this shim does not implement, so the trap is exercised rather than assumed: the call must print
   its own name and the address that called it and stop, not return a value.

   The symbol is named on the command line rather than compiled in, so this fixture cannot go stale when a group of
   names stops being trapped: scripts/row-shim-trap.sh takes the first name from the build's own trap list.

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
    if (argc < 3) { say("trap: usage: trap <shim.so> <symbol>\n"); return 2; }
    void (*call)(void) = (void (*)(void))dlsym(h, argv[2]);
    if (!call) { say("trap: the shim exports no such name to trap\n"); return 1; }
    say("trap: about to call ");
    say(argv[2]);
    say(", which the host cannot answer and this shim does not implement\n");
    call();
    say("trap: ");
    say(argv[2]);
    say(" returned, so the trap is not a trap\n");
    return 0;
}
