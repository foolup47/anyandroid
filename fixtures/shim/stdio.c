/* The stream the guest uses is the one this shim exports, reached through dlsym exactly as a guest's copy
   relocation would reach it: the object must be ours, and the write must land on the descriptor it names. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    const char *shim = argc > 1 ? argv[1] : "target/debug/libanyandroid_shim.so";
    void *h = dlopen(shim, RTLD_NOW);
    if (!h) { printf("stdio: the shim did not load: %s\n", dlerror()); return 1; }

    void **stderr_sym = (void **)dlsym(h, "stderr");
    if (!stderr_sym || !*stderr_sym) { printf("stdio: the shim exports no stderr object\n"); return 1; }

    unsigned long (*fwrite_fn)(const void *, unsigned long, unsigned long, void *) =
        (unsigned long (*)(const void *, unsigned long, unsigned long, void *))dlsym(h, "fwrite");
    int (*fileno_fn)(void *) = (int (*)(void *))dlsym(h, "fileno");
    if (!fwrite_fn || !fileno_fn) { printf("stdio: the shim exports no fwrite or fileno\n"); return 1; }

    void *ours = *stderr_sym;
    if (ours == (void *)stderr) { printf("stdio: the shim's stderr is glibc's stderr\n"); return 1; }
    if (fileno_fn(ours) != 2) { printf("stdio: the shim's stderr does not name descriptor 2\n"); return 1; }

    /* bionic's headers reach the standard streams as __sF[2], and this shim's stderr pointer has to be the same
       object or a guest that mixes the two writes to two objects on one descriptor. */
    void *sf = dlsym(h, "__sF");
    if (!sf) { printf("stdio: the shim exports no __sF array\n"); return 1; }
    /* The stride comes from the compiler, not from a literal: the row has to fail because the identity broke,
       not because a number in this fixture went stale. */
    unsigned long (*size_fn)(void) = (unsigned long (*)(void))dlsym(h, "shim_file_size");
    if (!size_fn) { printf("stdio: the shim does not report its FILE size\n"); return 1; }
    unsigned long stride = size_fn();
    void *sf2 = (char *)sf + 2 * stride;
    if (sf2 != ours) { printf("stdio: stderr is not __sF[2]\n"); return 1; }
    if (fileno_fn(sf2) != 2) { printf("stdio: __sF[2] does not name descriptor 2\n"); return 1; }

    const char *line = "stdio: a guest's write to the shim's stderr reached descriptor 2\n";
    unsigned long wrote = fwrite_fn(line, 1, strlen(line), ours);
    if (wrote != strlen(line)) { printf("stdio: fwrite wrote %lu of %lu bytes\n", wrote, (unsigned long)strlen(line)); return 1; }

    /* The one limit: the three static streams plus one per pool slot. A guest that opens more than the pool holds
       gets NULL and EMFILE, not a stream every later call would refuse, and closing one gives the slot back. */
    void *(*fopen_fn)(const char *, const char *) =
        (void *(*)(const char *, const char *))dlsym(h, "fopen");
    int (*fclose_fn)(void *) = (int (*)(void *))dlsym(h, "fclose");
    if (!fopen_fn || !fclose_fn) { printf("stdio: the shim exports no fopen or fclose\n"); return 1; }
    enum { LIMIT = 64 };
    void *held[LIMIT];
    for (int i = 0; i < LIMIT; i++) {
        held[i] = fopen_fn("/dev/null", "w");
        if (!held[i]) { printf("stdio: fopen refused stream %d of %d\n", i + 1, LIMIT); return 1; }
    }
    errno = 0;
    void *over = fopen_fn("/dev/null", "w");
    if (over) { printf("stdio: fopen handed out a %dth stream past a limit of %d\n", LIMIT + 1, LIMIT); return 1; }
    if (errno != EMFILE) { printf("stdio: fopen past the limit set errno %d, not EMFILE\n", errno); return 1; }
    if (fclose_fn(held[LIMIT / 2]) != 0) { printf("stdio: fclose on a pool stream failed\n"); return 1; }
    void *again = fopen_fn("/dev/null", "w");
    if (!again) { printf("stdio: a freed pool slot was not reusable\n"); return 1; }
    if (fclose_fn(again) != 0) { printf("stdio: fclose on the reused slot failed\n"); return 1; }
    for (int i = 0; i < LIMIT; i++) {
        if (i != LIMIT / 2 && fclose_fn(held[i]) != 0) { printf("stdio: fclose on stream %d failed\n", i); return 1; }
    }
    printf("stdio: %d streams held at once, the next fopen returned NULL with EMFILE, and a closed slot came back\n",
           LIMIT);

    /* A stream this shim does not own must trap rather than be guessed at: a plausible wrong descriptor is worse
       than a stop. That is checked in its own run, because the trap ends the process. */
    if (argc > 2 && strcmp(argv[2], "foreign") == 0) {
        unsigned char foreign[152];
        memset(foreign, 0, sizeof foreign);
        fwrite_fn("x", 1, 1, foreign);
        printf("stdio: a foreign stream was written to, so the check is not a check\n");
        return 1;
    }
    return 0;
}
