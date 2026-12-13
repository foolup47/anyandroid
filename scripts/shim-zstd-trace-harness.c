/* Calls the four ZSTD trace hooks and shows they are reached, answer 0, and are counted.
 *
 *     shim-zstd-trace-harness <shim.so>
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>

/* The signatures the pinned header declares: begin takes the context pointer and returns a ZSTD_TraceCtx (unsigned
   long long), end takes that ctx and the trace pointer and returns nothing (fixtures/zstd/zstd_trace.h). */
typedef unsigned long long (*begin_fn)(const void *);
typedef void (*end_fn)(unsigned long long, const void *);
typedef unsigned long (*counts_fn)(unsigned long *, unsigned long);

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s <shim.so>\n", argv[0]); return 2; }
    void *shim = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!shim) { fprintf(stderr, "harness: dlopen: %s\n", dlerror()); return 1; }
    begin_fn cbegin = (begin_fn)dlsym(shim, "ZSTD_trace_compress_begin");
    end_fn cend = (end_fn)dlsym(shim, "ZSTD_trace_compress_end");
    begin_fn dbegin = (begin_fn)dlsym(shim, "ZSTD_trace_decompress_begin");
    end_fn dend = (end_fn)dlsym(shim, "ZSTD_trace_decompress_end");
    counts_fn counts = (counts_fn)dlsym(shim, "anyandroid_zstd_trace_counts");
    if (!cbegin || !cend || !dbegin || !dend || !counts) { fprintf(stderr, "harness: a symbol is missing from the shim: %s\n", dlerror()); return 1; }

    unsigned long long r1 = cbegin(NULL);
    cend(r1, NULL);
    unsigned long long r3 = dbegin(NULL);
    dend(r3, NULL);
    printf("harness: the two begins answered %llu %llu and the two ends returned nothing\n", r1, r3);
    if (r1 || r3) { fprintf(stderr, "harness: a begin answered something other than 0\n"); return 1; }

    unsigned long seen[4] = {0, 0, 0, 0};
    unsigned long n = counts(seen, 4);
    printf("harness: the shim counted %lu hook(s) reached: %lu %lu %lu %lu\n", n, seen[0], seen[1], seen[2], seen[3]);
    if (n != 4 || seen[0] != 1 || seen[1] != 1 || seen[2] != 1 || seen[3] != 1) {
        fprintf(stderr, "harness: the hooks were not all reached exactly once\n"); return 1;
    }
    return 0;
}
