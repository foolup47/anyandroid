#!/usr/bin/env bash
# A5, reproduced by the gate: fetch the pinned APK, check both digests, extract the object outside the tree, load it
# against the shim built for its own census, call its own SHA256 over two vectors, and compare against a SHA-256 that
# lives in this repository.
#
# Two contracts this row keeps. It never fails the gate because the artifact is unavailable - no network, no cache,
# a fetch that times out - and it says which it did in its own output, so a green gate never implies the row ran.
# A digest that does not match the pin is not unavailability: the artifact changed, and that fails.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
. "$(dirname "$0")/fetch.sh"
require_linux "a5 sha256" "loads an Android ELF object and a Linux .so built by this row"
cd "$(dirname "$0")/.."

url=${A5_URL:-https://f-droid.org/repo/de.blinkt.openvpn_225.apk}
apk_sha=6d2d6dc8b84bd3c6628427d8dee5139eb48bd729d4a97442b441187e9899f698
apk_size=39458110
obj_sha=06a8b171fae6662e86d771f4963cb1ab681b7a26eaf88f7cc3c9858c8e3d8bd2
obj_size=5685872

cache=${A5_CACHE:-${TMPDIR:-/tmp}/anyandroid-a5}
mkdir -p "$cache"
apk=$cache/de.blinkt.openvpn_225.apk

skip() { echo "a5 sha256: skipped, $1 - the object's own digest is not reproduced in this run"; exit 0; }

if [ ! -f "$apk" ]; then
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "a5 sha256 apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 sha256 apk: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above"
    exit 0
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "a5 sha256 apk: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
    exit 1
  fi
fi

got_size=$(stat -c%s "$apk")
got_sha=$(sha256sum "$apk" | awk '{print $1}')
[ "$got_size" = "$apk_size" ] || { echo "a5 sha256: the APK at $apk is $got_size bytes, the pin says $apk_size"; exit 1; }
[ "$got_sha" = "$apk_sha" ] || { echo "a5 sha256: the APK at $apk has sha256 $got_sha, the pin says $apk_sha"; exit 1; }

objdir=$cache/extract
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libosslspeedtest.so' -d "$objdir"
obj=$objdir/lib/x86_64/libosslspeedtest.so
[ -f "$obj" ] || { echo "a5 sha256: the APK carries no lib/x86_64/libosslspeedtest.so"; exit 1; }
got_size=$(stat -c%s "$obj")
got_sha=$(sha256sum "$obj" | awk '{print $1}')
[ "$got_size" = "$obj_size" ] || { echo "a5 sha256: the object is $got_size bytes, the pin says $obj_size"; exit 1; }
[ "$got_sha" = "$obj_sha" ] || { echo "a5 sha256: the object has sha256 $got_sha, the pin says $obj_sha"; exit 1; }

# The shim built for this guest's census, and the nine bionic sonames pointing at it.
so=$cache/libanyandroid_shim_a5.so
# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-a5-sha256-shim-build.log
if ! SHIM_GUEST=osslspeedtest bash scripts/build-shim.sh "$so" > "$shim_build" 2>&1; then
  echo "row-a5-sha256: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
so=$(cd "$(dirname "$so")" && pwd)/$(basename "$so")
nine=$cache/nine
rm -rf "$nine"; mkdir -p "$nine"
for n in libz libOpenSLES libdl libm libandroid liblog libGLESv2 libGLESv1_CM libc; do ln -s "$so" "$nine/$n.so"; done

cat > "$cache/a5.c" <<'C'
/* The comparison's own SHA-256, written here so the expected digest is computed in the repository rather than read
 * from the object under test or typed in as a constant. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static const unsigned K[64] = {
0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2};
static unsigned R(unsigned x,int n){return (x>>n)|(x<<(32-n));}
static void sha256(const unsigned char *d, size_t n, unsigned char *out) {
    unsigned h[8]={0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19};
    size_t pad = (n % 64 < 56) ? 56 - (n % 64) : 120 - (n % 64);
    unsigned char *m = calloc(n + pad + 8, 1);
    memcpy(m, d, n); m[n] = 0x80;
    unsigned long long bits = (unsigned long long)n * 8;
    for (int i = 0; i < 8; i++) m[n + pad + i] = (unsigned char)(bits >> (56 - 8 * i));
    for (size_t off = 0; off < n + pad + 8; off += 64) {
        unsigned w[64];
        for (int i = 0; i < 16; i++) w[i] = (m[off+4*i]<<24)|(m[off+4*i+1]<<16)|(m[off+4*i+2]<<8)|m[off+4*i+3];
        for (int i = 16; i < 64; i++) {
            unsigned s0 = R(w[i-15],7)^R(w[i-15],18)^(w[i-15]>>3);
            unsigned s1 = R(w[i-2],17)^R(w[i-2],19)^(w[i-2]>>10);
            w[i] = w[i-16] + s0 + w[i-7] + s1;
        }
        unsigned a=h[0],b=h[1],c=h[2],dd=h[3],e=h[4],f=h[5],g=h[6],hh=h[7];
        for (int i = 0; i < 64; i++) {
            unsigned S1 = R(e,6)^R(e,11)^R(e,25);
            unsigned ch = (e & f) ^ ((~e) & g);
            unsigned t1 = hh + S1 + ch + K[i] + w[i];
            unsigned S0 = R(a,2)^R(a,13)^R(a,22);
            unsigned mj = (a & b) ^ (a & c) ^ (b & c);
            unsigned t2 = S0 + mj;
            hh=g; g=f; f=e; e=dd+t1; dd=c; c=b; b=a; a=t1+t2;
        }
        h[0]+=a; h[1]+=b; h[2]+=c; h[3]+=dd; h[4]+=e; h[5]+=f; h[6]+=g; h[7]+=hh;
    }
    for (int i = 0; i < 8; i++) { out[4*i]=h[i]>>24; out[4*i+1]=h[i]>>16; out[4*i+2]=h[i]>>8; out[4*i+3]=h[i]; }
    free(m);
}
static void hex(const unsigned char *b, char *o) { for (int i = 0; i < 32; i++) sprintf(o + 2*i, "%02x", b[i]); }
int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { printf("load libosslspeedtest: FAIL %s\n", dlerror()); return 2; }
    printf("load libosslspeedtest: ok\n");
    unsigned char *(*fn)(const unsigned char *, size_t, unsigned char *) =
        (unsigned char *(*)(const unsigned char *, size_t, unsigned char *))dlsym(h, "SHA256");
    if (!fn) { printf("dlsym SHA256: absent %s\n", dlerror()); return 3; }
    printf("dlsym SHA256: found\n");
    static unsigned char md[32], want[32];
    char g[65], w[65];
    int ok = 1;
    const char *abc = "abc";
    sha256((const unsigned char *)abc, 3, want); hex(want, w);
    unsigned char *r = fn((const unsigned char *)abc, 3, md); hex(md, g);
    printf("sha256(\"abc\"): object %s\n", g);
    printf("sha256(\"abc\"): computed here %s\n", w);
    printf("sha256(\"abc\"): %s\n", memcmp(md, want, 32) ? "MISMATCH" : "MATCH");
    ok = ok && !memcmp(md, want, 32);
    printf("return value equals the buffer it was given: %s\n", r == md ? "yes" : "no");
    size_t n = 1000000;
    unsigned char *big = malloc(n);
    memset(big, 'a', n);
    sha256(big, n, want); hex(want, w);
    fn(big, n, md); hex(md, g);
    printf("sha256(1e6 x 'a'): object %s\n", g);
    printf("sha256(1e6 x 'a'): computed here %s\n", w);
    printf("sha256(1e6 x 'a'): %s\n", memcmp(md, want, 32) ? "MISMATCH" : "MATCH");
    ok = ok && !memcmp(md, want, 32);
    free(big);

    /* The streaming entry points, which are what a real consumer of this object uses: the context the object builds
     * is exercised across three updates rather than one shot. */
    typedef struct { unsigned char opaque[1024]; } ctx_t;
    int (*init)(ctx_t *) = (int (*)(ctx_t *))dlsym(h, "SHA256_Init");
    int (*update)(ctx_t *, const void *, size_t) = (int (*)(ctx_t *, const void *, size_t))dlsym(h, "SHA256_Update");
    int (*finish)(unsigned char *, ctx_t *) = (int (*)(unsigned char *, ctx_t *))dlsym(h, "SHA256_Final");
    if (!init || !update || !finish) {
        printf("sha256 stream: the object does not export SHA256_Init, SHA256_Update and SHA256_Final together\n");
        return 1;
    }
    unsigned char msg[300];
    for (size_t i = 0; i < sizeof msg; i++) msg[i] = (unsigned char)(i * 7 + 3);
    sha256(msg, sizeof msg, want); hex(want, w);
    ctx_t ctx;
    memset(&ctx, 0, sizeof ctx);
    int rc = init(&ctx);
    rc = update(&ctx, msg, 100) && rc;
    rc = update(&ctx, msg + 100, 100) && rc;
    rc = update(&ctx, msg + 200, 100) && rc;
    rc = finish(md, &ctx) && rc;
    hex(md, g);
    printf("sha256 stream (Init, three Updates, Final): object %s\n", g);
    printf("sha256 stream (Init, three Updates, Final): computed here %s\n", w);
    printf("sha256 stream (Init, three Updates, Final): %s\n", memcmp(md, want, 32) ? "MISMATCH" : "MATCH");
    printf("sha256 stream: each call returned 1: %s\n", rc ? "yes" : "no");
    ok = ok && !memcmp(md, want, 32) && rc;

    printf("a5: %s\n", ok ? "the object's own SHA-256 agrees with an implementation computed here"
                         : "the object's own SHA-256 disagrees");
    return ok ? 0 : 1;
}
C
cc -O2 -o "$cache/a5" "$cache/a5.c" -ldl

echo "a5 sha256: ran, the APK and the object match their pins and the object loads against the shim built for the osslspeedtest census"
( cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" "$cache/a5" "$obj" )
