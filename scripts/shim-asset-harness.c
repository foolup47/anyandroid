/* Drives the shim's AAsset surface end to end against a real asset's bytes.
 *
 *     shim-asset-harness <shim.so> <asset name> <file with the same bytes>
 *
 * The bytes the shim returns are compared with the file's own bytes, not with a count: a registry that answers the
 * right length and the wrong contents passes every length check and fails this (docs/DECISIONS.md entry 349).
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int (*reg_fn)(const char *, const unsigned char *, size_t);
typedef void *(*fromjava_fn)(void *, void *);
typedef void *(*open_fn)(void *, const char *, int);
typedef long long (*len_fn)(void *);
typedef int (*read_fn)(void *, void *, size_t);
typedef long long (*seek_fn)(void *, long long, int);
typedef void (*close_fn)(void *);

int main(int argc, char **argv) {
    if (argc != 4) { fprintf(stderr, "usage: %s <shim.so> <asset name> <file>\n", argv[0]); return 2; }
    FILE *f = fopen(argv[3], "rb");
    if (!f) { perror("harness: fopen"); return 1; }
    fseek(f, 0, SEEK_END); long size = ftell(f); fseek(f, 0, SEEK_SET);
    unsigned char *expect = malloc(size ? (size_t)size : 1);
    if (size && fread(expect, 1, (size_t)size, f) != (size_t)size) { fprintf(stderr, "harness: short read\n"); return 1; }
    fclose(f);

    void *shim = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!shim) { fprintf(stderr, "harness: dlopen: %s\n", dlerror()); return 1; }
    reg_fn reg = (reg_fn)dlsym(shim, "anyandroid_asset_register");
    fromjava_fn fromjava = (fromjava_fn)dlsym(shim, "AAssetManager_fromJava");
    open_fn open_ = (open_fn)dlsym(shim, "AAssetManager_open");
    len_fn length = (len_fn)dlsym(shim, "AAsset_getLength64");
    read_fn read_ = (read_fn)dlsym(shim, "AAsset_read");
    seek_fn seek_ = (seek_fn)dlsym(shim, "AAsset_seek64");
    close_fn close_ = (close_fn)dlsym(shim, "AAsset_close");
    if (!reg || !fromjava || !open_ || !length || !read_ || !seek_ || !close_) {
        fprintf(stderr, "harness: a symbol is missing from the shim: %s\n", dlerror()); return 1;
    }

    if (reg(argv[2], expect, (size_t)size) != 0) { fprintf(stderr, "harness: the shim refused the registration\n"); return 1; }
    printf("harness: registered %s with %ld byte(s)\n", argv[2], size);

    void *manager = fromjava(NULL, NULL);
    if (!manager) { fprintf(stderr, "harness: AAssetManager_fromJava answered null\n"); return 1; }
    void *asset = open_(manager, argv[2], 0);
    if (!asset) { fprintf(stderr, "harness: AAssetManager_open answered null for a registered asset\n"); return 1; }

    long long reported = length(asset);
    printf("harness: length %lld, file %ld\n", reported, size);
    if (reported != size) { fprintf(stderr, "harness: the length does not match the file\n"); return 1; }

    unsigned char *got = malloc((size_t)size + 1);
    int n = read_(asset, got, (size_t)size + 1);
    printf("harness: read %d byte(s) of a %ld-byte asset when asked for %ld\n", n, size, size + 1);
    if (n != size) { fprintf(stderr, "harness: a read past the end did not stop at the end\n"); return 1; }
    if (memcmp(got, expect, (size_t)size) != 0) { fprintf(stderr, "harness: the bytes are not the file's bytes\n"); return 1; }
    printf("harness: the bytes are the file's bytes\n");

    int after_end = read_(asset, got, 16);
    printf("harness: read at the end returned %d\n", after_end);
    if (after_end != 0) { fprintf(stderr, "harness: a read at the end returned data\n"); return 1; }

    long long at = seek_(asset, 0, 0);
    if (at != 0) { fprintf(stderr, "harness: SEEK_SET 0 answered %lld\n", at); return 1; }
    int head = read_(asset, got, 4);
    if (head != 4 || memcmp(got, expect, 4) != 0) { fprintf(stderr, "harness: the first four bytes after a rewind are wrong\n"); return 1; }
    printf("harness: a rewind and a four-byte read returned the file's first four bytes\n");
    long long refused = seek_(asset, -1, 0);
    printf("harness: a seek to -1 from the start answered %lld\n", refused);
    if (refused != -1) { fprintf(stderr, "harness: a seek before the start was not refused\n"); return 1; }
    close_(asset);

    void *missing = open_(manager, "no/such/asset", 0);
    printf("harness: opening an unregistered name answered %s\n", missing ? "a handle" : "null");
    if (missing) { fprintf(stderr, "harness: an unregistered name returned a handle\n"); return 1; }
    free(got); free(expect);
    return 0;
}
