/* Drives the shim's ALooper surface: no looper before prepare, the same one after, a timeout that waits, and an
 * infinite wait refused rather than blocked on.
 *
 *     shim-looper-harness <shim.so>
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <time.h>

typedef void *(*prepare_fn)(int);
typedef void *(*forthread_fn)(void);
typedef int (*poll_fn)(int, int *, int *, void **);

static double seconds(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <shim.so>\n", argv[0]); return 2; }
    void *shim = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!shim) { fprintf(stderr, "harness: dlopen: %s\n", dlerror()); return 1; }
    prepare_fn prepare = (prepare_fn)dlsym(shim, "ALooper_prepare");
    forthread_fn forthread = (forthread_fn)dlsym(shim, "ALooper_forThread");
    poll_fn poll = (poll_fn)dlsym(shim, "ALooper_pollOnce");
    if (!prepare || !forthread || !poll) { fprintf(stderr, "harness: a symbol is missing from the shim: %s\n", dlerror()); return 1; }

    printf("harness: before prepare, forThread answered %s\n", forthread() ? "a looper" : "null");
    if (forthread()) { fprintf(stderr, "harness: a looper existed before prepare\n"); return 1; }

    void *first = prepare(0);
    void *second = prepare(0);
    printf("harness: prepare answered %s twice, and forThread agrees: %s\n",
           first == second ? "the same looper" : "different loopers",
           forthread() == first ? "yes" : "no");
    if (!first || first != second || forthread() != first) { fprintf(stderr, "harness: prepare is not per-thread and stable\n"); return 1; }

    int fd = 0, events = 0;
    void *data = (void *)1;
    double start = seconds();
    int rc = poll(120, &fd, &events, &data);
    double elapsed = seconds() - start;
    printf("harness: pollOnce(120) answered %d after %.0f ms, fd %d, events %d, data %s\n",
           rc, elapsed * 1000.0, fd, events, data ? "set" : "null");
    if (rc != -3) { fprintf(stderr, "harness: a poll with no source did not time out\n"); return 1; }
    if (elapsed < 0.100) { fprintf(stderr, "harness: the poll returned before its timeout\n"); return 1; }
    if (fd != -1 || events != 0 || data != NULL) { fprintf(stderr, "harness: a timeout left an event behind\n"); return 1; }

    int infinite = poll(-1, &fd, &events, &data);
    printf("harness: pollOnce(-1) answered %d\n", infinite);
    if (infinite != -4) { fprintf(stderr, "harness: an infinite wait was not refused\n"); return 1; }
    return 0;
}
