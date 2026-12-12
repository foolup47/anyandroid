/* The pthread objects are bionic-shaped, so this fixture allocates four bytes and hands the address over: a
   four-byte mutex is the whole point, and a fixture that used glibc's pthread_mutex_t would test the wrong thing.
   The shim is loaded with dlopen and reached with dlsym, which is how a guest reaches it. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <unistd.h>

static void say(const char *s) {
    unsigned long n = 0;
    while (s[n]) n++;
    (void)write(1, s, n);
}

typedef int (*mutex_fn)(void *);
typedef int (*attr_fn)(int *);

static unsigned char mutex_storage[4] __attribute__((aligned(4)));

int main(int argc, char **argv) {
    const char *shim = argc > 1 ? argv[1] : "target/debug/libanyandroid_shim.so";
    void *h = dlopen(shim, RTLD_NOW);
    if (!h) { say("pthread: the shim did not load\n"); return 1; }

    int (*init)(void *, const void *) = (int (*)(void *, const void *))dlsym(h, "pthread_mutex_init");
    mutex_fn lock = (mutex_fn)dlsym(h, "pthread_mutex_lock");
    mutex_fn trylock = (mutex_fn)dlsym(h, "pthread_mutex_trylock");
    mutex_fn unlock = (mutex_fn)dlsym(h, "pthread_mutex_unlock");
    attr_fn attr_init = (attr_fn)dlsym(h, "pthread_mutexattr_init");
    int (*attr_settype)(int *, int) = (int (*)(int *, int))dlsym(h, "pthread_mutexattr_settype");
    int (*attr_gettype)(const int *, int *) = (int (*)(const int *, int *))dlsym(h, "pthread_mutexattr_gettype");
    if (!init || !lock || !trylock || !unlock || !attr_init || !attr_settype || !attr_gettype) {
        say("pthread: the shim does not export the mutex family\n");
        return 1;
    }

    int attr = 0, type = -1;
    if (init(mutex_storage, 0) != 0) { say("pthread: init failed\n"); return 1; }
    if (lock(mutex_storage) != 0) { say("pthread: lock failed\n"); return 1; }
    if (trylock(mutex_storage) != 16) { say("pthread: trylock on a held mutex did not return EBUSY\n"); return 1; }
    if (unlock(mutex_storage) != 0) { say("pthread: unlock failed\n"); return 1; }
    if (trylock(mutex_storage) != 0) { say("pthread: trylock on a free mutex did not succeed\n"); return 1; }
    if (unlock(mutex_storage) != 0) { say("pthread: unlock failed\n"); return 1; }

    if (attr_init(&attr) != 0) { say("pthread: attr init failed\n"); return 1; }
    if (attr_settype(&attr, 2) != 0) { say("pthread: attr settype failed\n"); return 1; }
    if (attr_gettype(&attr, &type) != 0 || type != 2) { say("pthread: attr type did not round-trip\n"); return 1; }

    say("pthread: a four-byte mutex locks, refuses a second lock with EBUSY, unlocks, and its attributes round-trip\n");
    return 0;
}
