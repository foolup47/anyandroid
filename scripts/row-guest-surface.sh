#!/usr/bin/env bash
# The guest surface, end to end on the real pinned object: its allocator, its stdio through BIO, its streaming SHA-256,
# and the shim's stream table under threads, all in one process, with the digest computed outside the object.
#
# One row for the stage rather than one per function (docs/DECISIONS.md entry 291). It can fail: a wrong digest, a
# refused stream, a corrupted allocation or two threads handed one slot each stop it with a line naming which half.
# `SURFACE_SELFTEST=1` corrupts the expected digest on purpose and must fail, which is how the row shows it is not
# green by construction.
#
# The skip contract is the A5 rows': an unavailable artifact skips with a named reason and exit 0, a digest that does
# not match the pin fails.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
. "$(dirname "$0")/fetch.sh"
require_linux "guest surface" "loads an Android ELF object and a Linux .so built by this row"
cd "$(dirname "$0")/.."

url=${A5_URL:-https://f-droid.org/repo/de.blinkt.openvpn_225.apk}
apk_sha=6d2d6dc8b84bd3c6628427d8dee5139eb48bd729d4a97442b441187e9899f698
apk_size=39458110
obj_sha=06a8b171fae6662e86d771f4963cb1ab681b7a26eaf88f7cc3c9858c8e3d8bd2
obj_size=5685872

cache=${A5_CACHE:-${TMPDIR:-/tmp}/anyandroid-a5}
mkdir -p "$cache"
apk=$cache/de.blinkt.openvpn_225.apk
skip() { echo "guest surface: skipped, $1 - the object's whole path is not exercised in this run"; exit 0; }

if [ ! -f "$apk" ]; then
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "guest surface apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    echo "guest surface apk: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above"
    exit 0
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "guest surface apk: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
    exit 1
  fi
fi
[ "$(stat -c%s "$apk")" = "$apk_size" ] || { echo "guest surface: the APK is $(stat -c%s "$apk") bytes, the pin says $apk_size"; exit 1; }
[ "$(sha256sum "$apk" | awk '{print $1}')" = "$apk_sha" ] || { echo "guest surface: the APK does not match its pin"; exit 1; }

objdir=$cache/extract
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libosslspeedtest.so' -d "$objdir"
obj=$objdir/lib/x86_64/libosslspeedtest.so
[ "$(stat -c%s "$obj")" = "$obj_size" ] || { echo "guest surface: the object is $(stat -c%s "$obj") bytes, the pin says $obj_size"; exit 1; }
[ "$(sha256sum "$obj" | awk '{print $1}')" = "$obj_sha" ] || { echo "guest surface: the object does not match its pin"; exit 1; }

so=$cache/libanyandroid_shim_a5.so
# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-guest-surface-shim-build.log
if ! SHIM_GUEST=osslspeedtest bash scripts/build-shim.sh "$so" > "$shim_build" 2>&1; then
  echo "row-guest-surface: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
so=$(cd "$(dirname "$so")" && pwd)/$(basename "$so")
nine=$cache/nine
rm -rf "$nine"; mkdir -p "$nine"
for n in libz libOpenSLES libdl libm libandroid liblog libGLESv2 libGLESv1_CM libc; do ln -s "$so" "$nine/$n.so"; done

# The 300 bytes the object hashes and the digest of them, computed here rather than by the object or by hand.
input=$cache/surface-300.bin
python3 - "$input" <<'PY'
import sys
open(sys.argv[1], 'wb').write(bytes(((i * 7 + 13) & 0xff) for i in range(300)))
PY
digest=$(sha256sum "$input" | awk '{print $1}')
if [ "${SURFACE_SELFTEST:-0}" = "1" ]; then
  digest="0000000000000000000000000000000000000000000000000000000000000000"
  echo "guest surface: self-test, the expected digest is deliberately wrong and this run must fail"
fi

cat > "$cache/surface.c" <<'C'
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { LIMIT = 64 };

static void *(*fopen_fn)(const char *, const char *);
static int (*fclose_fn)(void *);
static int (*fileno_fn)(void *);
static void *(*alloc_fn)(int);
static int (*release_fn)(void *);
static int (*free_slots_fn)(void);
static pthread_barrier_t start;

static void *slot_worker(void *arg) {
    pthread_barrier_wait(&start);
    return alloc_fn((int)(1000 + (long)arg));
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc < 4) { printf("guest surface: need the shim, the object and the expected digest\n"); return 1; }
    void *shim = dlopen(argv[1], RTLD_NOW);
    if (!shim) { printf("guest surface: the shim did not load: %s\n", dlerror()); return 1; }
    void *h = dlopen(argv[2], RTLD_NOW);
    if (!h) { printf("guest surface: the object did not load: %s\n", dlerror()); return 1; }

    /* 1. The allocator the object's own code uses. */
    void *(*cmalloc)(size_t, const char *, int) = (void *(*)(size_t, const char *, int))dlsym(h, "CRYPTO_malloc");
    void (*cfree)(void *, const char *, int) = (void (*)(void *, const char *, int))dlsym(h, "CRYPTO_free");
    if (!cmalloc || !cfree) { printf("guest surface: the object does not export CRYPTO_malloc/CRYPTO_free\n"); return 1; }
    unsigned char *p = cmalloc(64, "surface", 1);
    if (!p) { printf("guest surface: CRYPTO_malloc returned null\n"); return 1; }
    for (int i = 0; i < 64; i++) p[i] = (unsigned char)(i ^ 0x5a);
    for (int i = 0; i < 64; i++) if (p[i] != (unsigned char)(i ^ 0x5a)) { printf("guest surface: the bytes through CRYPTO_malloc did not survive\n"); return 1; }
    cfree(p, "surface", 1);
    unsigned char *q = cmalloc(4096, "surface", 2);
    if (!q) { printf("guest surface: CRYPTO_malloc returned null on the second call\n"); return 1; }
    memset(q, 0xa5, 4096);
    cfree(q, "surface", 2);
    printf("guest surface: allocator moved 64 and 4096 bytes through CRYPTO_malloc/CRYPTO_free\n");

    /* 2. Its stdio, through its own BIO file path: fopen, fprintf and fclose inside the shim. */
    void *(*bio_new_file)(const char *, const char *) = (void *(*)(const char *, const char *))dlsym(h, "BIO_new_file");
    int (*bio_printf)(void *, const char *, ...) = (int (*)(void *, const char *, ...))dlsym(h, "BIO_printf");
    int (*bio_free)(void *) = (int (*)(void *))dlsym(h, "BIO_free");
    if (!bio_new_file || !bio_printf || !bio_free) { printf("guest surface: the object does not export the BIO file path\n"); return 1; }
    void *bio = bio_new_file("/dev/null", "w");
    if (!bio) { printf("guest surface: BIO_new_file returned null\n"); return 1; }
    char expect[32];
    snprintf(expect, sizeof expect, "surface %d\n", 16);
    int wrote = bio_printf(bio, "surface %d\n", 16);
    if (wrote != (int)strlen(expect)) { printf("guest surface: BIO_printf wrote %d bytes, not %d\n", wrote, (int)strlen(expect)); return 1; }
    if (bio_free(bio) != 1) { printf("guest surface: BIO_free did not return 1\n"); return 1; }
    printf("guest surface: BIO file path wrote %d bytes through the shim's stdio\n", wrote);

    /* 3. Its streaming SHA-256 over the 300 bytes, compared with a digest computed outside this process. */
    void *(*sha_init)(void *) = (void *(*)(void *))dlsym(h, "SHA256_Init");
    void *(*sha_update)(void *, const void *, size_t) = (void *(*)(void *, const void *, size_t))dlsym(h, "SHA256_Update");
    void *(*sha_final)(unsigned char *, void *) = (void *(*)(unsigned char *, void *))dlsym(h, "SHA256_Final");
    if (!sha_init || !sha_update || !sha_final) { printf("guest surface: the object does not export SHA256_Init/Update/Final\n"); return 1; }
    unsigned char ctx[512];
    memset(ctx, 0, sizeof ctx);
    unsigned char input[300];
    for (int i = 0; i < 300; i++) input[i] = (unsigned char)((i * 7 + 13) & 0xff);
    unsigned char out[32];
    if (!sha_init(ctx)) { printf("guest surface: SHA256_Init failed\n"); return 1; }
    sha_update(ctx, input, 100);
    sha_update(ctx, input + 100, 100);
    sha_update(ctx, input + 200, 100);
    if (!sha_final(out, ctx)) { printf("guest surface: SHA256_Final failed\n"); return 1; }
    char hex[65];
    for (int i = 0; i < 32; i++) sprintf(hex + i * 2, "%02x", out[i]);
    if (strcmp(hex, argv[3]) != 0) {
        printf("guest surface: streaming SHA-256 over 300 bytes produced %s, expected %s\n", hex, argv[3]);
        return 1;
    }
    printf("guest surface: streaming SHA-256 over 300 bytes matched %s\n", hex);

    /* 4. The shim's stream table under threads: one owner, one lock, one slot per caller. */
    fopen_fn = (void *(*)(const char *, const char *))dlsym(shim, "fopen");
    fclose_fn = (int (*)(void *))dlsym(shim, "fclose");
    fileno_fn = (int (*)(void *))dlsym(shim, "fileno");
    alloc_fn = (void *(*)(int))dlsym(shim, "shim_stream_alloc");
    release_fn = (int (*)(void *))dlsym(shim, "shim_stream_release");
    free_slots_fn = (int (*)(void))dlsym(shim, "shim_stream_free_slots");
    if (!fopen_fn || !fclose_fn || !fileno_fn || !alloc_fn || !release_fn || !free_slots_fn) {
        printf("guest surface: the shim does not export its stream table\n");
        return 1;
    }
    if (free_slots_fn() != LIMIT) { printf("guest surface: %d slots free before any open, not %d\n", free_slots_fn(), LIMIT); return 1; }
    for (int round = 0; round < 20; round++) {
        pthread_barrier_init(&start, NULL, LIMIT);
        pthread_t t[LIMIT];
        for (long i = 0; i < LIMIT; i++) pthread_create(&t[i], NULL, slot_worker, (void *)i);
        void *slots[LIMIT];
        for (int i = 0; i < LIMIT; i++) pthread_join(t[i], &slots[i]);
        pthread_barrier_destroy(&start);
        for (int i = 0; i < LIMIT; i++) {
            if (!slots[i]) { printf("guest surface: the allocator refused a slot with %d free\n", free_slots_fn()); return 1; }
            for (int j = i + 1; j < LIMIT; j++) if (slots[i] == slots[j]) { printf("guest surface: two threads were given the same slot\n"); return 1; }
        }
        if (free_slots_fn() != 0) { printf("guest surface: %d slots free with all %d taken\n", free_slots_fn(), LIMIT); return 1; }
        for (int i = 0; i < LIMIT; i++) if (release_fn(slots[i]) != 0) { printf("guest surface: a slot was not released\n"); return 1; }
        if (free_slots_fn() != LIMIT) { printf("guest surface: %d slots free after releasing %d\n", free_slots_fn(), LIMIT); return 1; }
    }
    void *held[LIMIT];
    int fds[LIMIT];
    for (int i = 0; i < LIMIT; i++) {
        held[i] = fopen_fn("/dev/null", "w");
        if (!held[i]) { printf("guest surface: fopen refused stream %d of %d\n", i + 1, LIMIT); return 1; }
        fds[i] = fileno_fn(held[i]);
        for (int j = 0; j < i; j++) {
            if (held[j] == held[i]) { printf("guest surface: two callers were handed the same stream\n"); return 1; }
            if (fds[j] == fds[i]) { printf("guest surface: two streams name descriptor %d\n", fds[i]); return 1; }
        }
    }
    errno = 0;
    if (fopen_fn("/dev/null", "w")) { printf("guest surface: a %dth stream was handed out\n", LIMIT + 1); return 1; }
    if (errno != EMFILE) { printf("guest surface: the open past the limit set errno %d, not EMFILE\n", errno); return 1; }
    for (int i = 0; i < LIMIT; i++) if (fclose_fn(held[i]) != 0) { printf("guest surface: fclose failed on stream %d\n", i); return 1; }
    if (free_slots_fn() != LIMIT) { printf("guest surface: %d slots free after closing all %d\n", free_slots_fn(), LIMIT); return 1; }
    printf("guest surface: 64 threads took 64 streams from one table, all distinct, all slots returned\n");
    printf("guest surface: the whole path passed: allocator, stdio, digest, stream table\n");
    return 0;
}
C

bin=$cache/surface
cc -pthread -o "$bin" "$cache/surface.c" -ldl || { echo "guest surface: the harness did not build"; exit 1; }
out=$cache/surface.out
set +e
LD_LIBRARY_PATH=$nine "$bin" "$so" "$obj" "$digest" > "$out" 2>&1
rc=$?
set -e
if [ "$rc" != 0 ]; then
  echo "guest surface: the path failed (exit $rc)"
  head -5 "$out"
  exit 1
fi
for want in \
  "guest surface: allocator moved 64 and 4096 bytes through CRYPTO_malloc/CRYPTO_free" \
  "guest surface: BIO file path wrote 11 bytes through the shim's stdio" \
  "guest surface: streaming SHA-256 over 300 bytes matched $digest" \
  "guest surface: 64 threads took 64 streams from one table, all distinct, all slots returned" \
  "guest surface: the whole path passed: allocator, stdio, digest, stream table"; do
  grep -qxF "$want" "$out" || { echo "guest surface: the path did not print: $want"; head -5 "$out"; exit 1; }
done
cat "$out"
