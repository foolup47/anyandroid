/* Slot allocation and stream ownership are one rule under one lock, and the way to know that is to run it with several
   threads at once and count: every stream distinct, every descriptor distinct, and every slot back after the closes.
   The shim's own lock is what is under test, so this fixture must not hold a lock of its own across a shim call. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>

enum { LIMIT = 64 };
enum { THREADS = LIMIT, PER_THREAD = 1 };

static void *(*fopen_fn)(const char *, const char *);
static int (*fclose_fn)(void *);
static int (*free_slots_fn)(void);
static void *(*alloc_fn)(int);
static int (*release_fn)(void *);

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static void *got[LIMIT];
static int got_fd[LIMIT];
static int got_n;

static int (*fileno_fn)(void *);
static pthread_barrier_t start;

/* The slot allocator on its own: the fopen path calls dlsym before it reaches here, and dlsym's own lock hides the
   window this row is hunting. Calling the allocator directly is the same function the guest's fopen reaches. */
static void *raw_worker(void *arg) {
    long id = (long)arg;
    pthread_barrier_wait(&start);
    void *s = alloc_fn((int)(1000 + id));
    return s;
}

static void *worker(void *arg) {
    (void)arg;
    /* Every thread reaches for a slot at the same moment: the window between taking a slot and recording it is what
       this row exists to hit, so the threads are released together rather than started one after another. */
    pthread_barrier_wait(&start);
    for (int i = 0; i < PER_THREAD; i++) {
        void *s = fopen_fn("/dev/null", "w");
        if (!s) return (void *)1;
        int fd = fileno_fn(s);
        pthread_mutex_lock(&mu);
        if (got_n < LIMIT) { got[got_n] = s; got_fd[got_n] = fd; got_n++; }
        pthread_mutex_unlock(&mu);
    }
    return (void *)0;
}

int main(int argc, char **argv) {
    const char *shim = argc > 1 ? argv[1] : "target/debug/libanyandroid_shim.so";
    void *h = dlopen(shim, RTLD_NOW);
    if (!h) { printf("stdio threads: the shim did not load: %s\n", dlerror()); return 1; }
    fopen_fn = (void *(*)(const char *, const char *))dlsym(h, "fopen");
    fclose_fn = (int (*)(void *))dlsym(h, "fclose");
    fileno_fn = (int (*)(void *))dlsym(h, "fileno");
    free_slots_fn = (int (*)(void))dlsym(h, "shim_stream_free_slots");
    if (!fopen_fn || !fclose_fn || !fileno_fn || !free_slots_fn) {
        printf("stdio threads: the shim does not export what this fixture calls\n");
        return 1;
    }
    alloc_fn = (void *(*)(int))dlsym(h, "shim_stream_alloc");
    release_fn = (int (*)(void *))dlsym(h, "shim_stream_release");
    if (!alloc_fn || !release_fn) { printf("stdio threads: the shim does not export its slot allocator\n"); return 1; }
    if (free_slots_fn() != LIMIT) { printf("stdio threads: %d slots free before any open, not %d\n", free_slots_fn(), LIMIT); return 1; }

    /* Every thread calls the allocator at the same instant, so the check is that the lock is what makes a slot
       exclusive, not that the scheduler happened to space the calls out. */
    for (int round = 0; round < 20; round++) {
        pthread_barrier_init(&start, NULL, THREADS);
        pthread_t raw[THREADS];
        for (long i = 0; i < THREADS; i++) pthread_create(&raw[i], NULL, raw_worker, (void *)i);
        void *slots[THREADS];
        for (int i = 0; i < THREADS; i++) pthread_join(raw[i], &slots[i]);
        pthread_barrier_destroy(&start);
        for (int i = 0; i < THREADS; i++) {
            if (!slots[i]) { printf("stdio threads: the allocator refused a slot with %d free\n", free_slots_fn()); return 1; }
            for (int j = i + 1; j < THREADS; j++) {
                if (slots[i] == slots[j]) { printf("stdio threads: two threads were given the same slot %p\n", slots[i]); return 1; }
            }
        }
        if (free_slots_fn() != 0) { printf("stdio threads: %d slots free with all %d taken\n", free_slots_fn(), THREADS); return 1; }
        for (int i = 0; i < THREADS; i++) {
            if (release_fn(slots[i]) != 0) { printf("stdio threads: a slot was not released\n"); return 1; }
        }
        if (free_slots_fn() != LIMIT) { printf("stdio threads: %d slots free after releasing %d\n", free_slots_fn(), THREADS); return 1; }
    }
    printf("stdio threads: %d threads took a slot from the allocator at once in 20 rounds, every slot distinct and returned\n",
           THREADS);

    for (int round = 0; round < 20; round++) {
        got_n = 0;
        pthread_barrier_init(&start, NULL, THREADS);
        pthread_t t[THREADS];
        for (int i = 0; i < THREADS; i++) {
            if (pthread_create(&t[i], NULL, worker, NULL) != 0) { printf("stdio threads: a thread did not start\n"); return 1; }
        }
        for (int i = 0; i < THREADS; i++) {
            void *r = NULL;
            pthread_join(t[i], &r);
            if (r) { printf("stdio threads: a thread was refused a stream while %d slots were free\n", free_slots_fn()); return 1; }
        }
        pthread_barrier_destroy(&start);
        if (got_n != LIMIT) { printf("stdio threads: %d streams came back, not %d\n", got_n, LIMIT); return 1; }
        for (int i = 0; i < LIMIT; i++) {
            for (int j = i + 1; j < LIMIT; j++) {
                if (got[i] == got[j]) { printf("stdio threads: two callers were handed the same stream %p\n", got[i]); return 1; }
                if (got_fd[i] == got_fd[j]) { printf("stdio threads: two streams name descriptor %d\n", got_fd[i]); return 1; }
            }
        }
        if (free_slots_fn() != 0) { printf("stdio threads: %d slots free with %d streams open\n", free_slots_fn(), LIMIT); return 1; }
        errno = 0;
        if (fopen_fn("/dev/null", "w")) { printf("stdio threads: a %dth stream was handed out\n", LIMIT + 1); return 1; }
        if (errno != EMFILE) { printf("stdio threads: the open past the limit set errno %d, not EMFILE\n", errno); return 1; }
        for (int i = 0; i < LIMIT; i++) {
            if (fclose_fn(got[i]) != 0) { printf("stdio threads: fclose failed on stream %d\n", i); return 1; }
        }
        if (free_slots_fn() != LIMIT) { printf("stdio threads: %d slots free after closing all %d, not %d\n", free_slots_fn(), LIMIT, LIMIT); return 1; }
    }
    printf("stdio threads: %d threads opened %d streams at once in 20 rounds, every stream and every descriptor distinct\n",
           THREADS, LIMIT);
    printf("stdio threads: free slots %d before, 0 during, %d after, and the open past the limit returned NULL with EMFILE\n",
           LIMIT, LIMIT);
    return 0;
}
