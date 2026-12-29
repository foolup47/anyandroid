#!/usr/bin/env bash
# It was a known red probe for one run: the shim's own fopen handed back a stream its own fwrite did not recognise as
# owned, so the object's BIO file path trapped (entry 286). The ownership table was unified and this became a gate row
# (entry 287).
#
# A forwarded name that resolves but is wrong breaks first on the paths an object uses constantly: its allocator and
# its stdio. This row calls the object's own CRYPTO_malloc/CRYPTO_free and its BIO file path, which reach malloc/free
# and fopen/fprintf/fclose inside the shim, and checks what comes back against values computed here (docs/DECISIONS.md
# entry 286). It skips with a named reason when the pinned artifact is unavailable, the same contract as the A5 row.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
. "$(dirname "$0")/fetch.sh"
require_linux "a5 forwarded" "loads an Android ELF object and a Linux .so built by this row"
cd "$(dirname "$0")/.."

url=${A5_URL:-https://f-droid.org/repo/de.blinkt.openvpn_225.apk}
apk_sha=6d2d6dc8b84bd3c6628427d8dee5139eb48bd729d4a97442b441187e9899f698
apk_size=39458110
obj_sha=06a8b171fae6662e86d771f4963cb1ab681b7a26eaf88f7cc3c9858c8e3d8bd2
obj_size=5685872

cache=${A5_CACHE:-${TMPDIR:-/tmp}/anyandroid-a5}
mkdir -p "$cache"
apk=$cache/de.blinkt.openvpn_225.apk
skip() { echo "a5 forwarded: skipped, $1 - the forwarded names are not exercised in this run"; exit 0; }

if [ ! -f "$apk" ]; then
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "a5 forwarded apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 forwarded apk: skipped unexpectedly (environment): the pinned APK could not be fetched, which is an environment; the fetch's own reason is above"
    exit 0
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "a5 forwarded apk: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
    exit 1
  fi
fi
[ "$(stat -c%s "$apk")" = "$apk_size" ] || { echo "a5 forwarded: the APK is $(stat -c%s "$apk") bytes, the pin says $apk_size"; exit 1; }
[ "$(sha256sum "$apk" | awk '{print $1}')" = "$apk_sha" ] || { echo "a5 forwarded: the APK does not match its pin"; exit 1; }

objdir=$cache/extract
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libosslspeedtest.so' -d "$objdir"
obj=$objdir/lib/x86_64/libosslspeedtest.so
[ "$(stat -c%s "$obj")" = "$obj_size" ] || { echo "a5 forwarded: the object is $(stat -c%s "$obj") bytes, the pin says $obj_size"; exit 1; }
[ "$(sha256sum "$obj" | awk '{print $1}')" = "$obj_sha" ] || { echo "a5 forwarded: the object does not match its pin"; exit 1; }

so=$cache/libanyandroid_shim_a5.so
# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-a5-forwarded-shim-build.log
if ! SHIM_GUEST=osslspeedtest bash scripts/build-shim.sh "$so" > "$shim_build" 2>&1; then
  echo "row-a5-forwarded: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
so=$(cd "$(dirname "$so")" && pwd)/$(basename "$so")
nine=$cache/nine
rm -rf "$nine"; mkdir -p "$nine"
for n in libz libOpenSLES libdl libm libandroid liblog libGLESv2 libGLESv1_CM libc; do ln -s "$so" "$nine/$n.so"; done

cat > "$cache/fwd.c" <<'C'
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { printf("a5 forwarded: load FAIL %s\n", dlerror()); return 2; }
    void *(*cmalloc)(size_t, const char *, int) = (void *(*)(size_t, const char *, int))dlsym(h, "CRYPTO_malloc");
    void (*cfree)(void *, const char *, int) = (void (*)(void *, const char *, int))dlsym(h, "CRYPTO_free");
    void *(*bio_new_file)(const char *, const char *) = (void *(*)(const char *, const char *))dlsym(h, "BIO_new_file");
    int (*bio_printf)(void *, const char *, ...) = (int (*)(void *, const char *, ...))dlsym(h, "BIO_printf");
    int (*bio_free)(void *) = (int (*)(void *))dlsym(h, "BIO_free");
    if (!cmalloc || !cfree || !bio_new_file || !bio_printf || !bio_free) {
        printf("a5 forwarded: the object does not export CRYPTO_malloc, CRYPTO_free, BIO_new_file, BIO_printf and BIO_free together\n");
        return 1;
    }
    int bad = 0;

    /* The allocator the object's own code uses: malloc and free inside the shim. */
    unsigned char *p = cmalloc(64, "row", 1);
    if (!p) { printf("a5 forwarded: CRYPTO_malloc returned null\n"); return 1; }
    for (int i = 0; i < 64; i++) p[i] = (unsigned char)(i ^ 0x5a);
    int same = 1;
    for (int i = 0; i < 64; i++) if (p[i] != (unsigned char)(i ^ 0x5a)) same = 0;
    cfree(p, "row", 1);
    if (!same) { printf("a5 forwarded: the bytes written through CRYPTO_malloc did not survive\n"); bad++; }

    /* A second allocation after the free: a forward that corrupts the heap fails here rather than later. */
    unsigned char *q = cmalloc(4096, "row", 2);
    if (!q) { printf("a5 forwarded: CRYPTO_malloc returned null on the second call\n"); return 1; }
    memset(q, 0xa5, 4096);
    cfree(q, "row", 2);

    printf("a5 forwarded: CRYPTO_malloc/CRYPTO_free moved 64 bytes and freed, then allocated and freed 4096 more\n");

    /* stdio, through the object's file BIO: fopen, fprintf and fclose inside the shim. */
    void *bio = bio_new_file("/dev/null", "w");
    if (!bio) { printf("a5 forwarded: BIO_new_file returned null, so fopen inside the shim did not answer\n"); return 1; }
    int wrote = bio_printf(bio, "a5 forwarded %d\n", 42);
    int freed = bio_free(bio);
    if (wrote <= 0) { printf("a5 forwarded: BIO_printf returned %d\n", wrote); bad++; }
    if (freed != 1) { printf("a5 forwarded: BIO_free returned %d\n", freed); bad++; }

    printf("a5 forwarded: BIO_new_file opened /dev/null, BIO_printf wrote %d bytes, BIO_free returned %d\n", wrote, freed);
    printf("a5 forwarded: %s\n", bad ? "a forwarded name behaved wrongly" : "every forwarded name did what the call asked");
    return bad ? 1 : 0;
}
C
cc -O2 -o "$cache/fwd" "$cache/fwd.c" -ldl
( cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" "$cache/fwd" "$obj" )
