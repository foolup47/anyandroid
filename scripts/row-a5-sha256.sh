#!/usr/bin/env bash
# A5, reproduced by the gate: fetch the pinned APK, check both digests, extract the object outside the tree, load it
# against the shim built for its own census, call its own SHA256 over two vectors, and compare against a SHA-256 that
# lives in this repository.
#
# One contract, and this row used to state the opposite of it (docs/DECISIONS.md entry 814). `scripts/fetch.sh` says, in its
# own words, "A caller that cannot fetch must fail rather than skip: a timeout is not a statement that the row does not
# apply." This row's header said the opposite - that it never fails the gate for an unavailable artifact - so a skipped row
# and a row that never ran looked the same, and a green gate could not tell them apart. The fetch contract wins: no arrival at
# all and a transfer that stopped part-way both fail this row, each in its own sentence, and a digest that does not match the
# pin fails in a third. This reverses entries 688, 690 and 691, which is argued in entry 814 rather than here.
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
# The rate this row is willing to wait for, and why it is this number. Six measurements. The three the row was sized from:
# 292,315 B/s (a7da09e, AMD EPYC 7763), 383,088 B/s (7c109be, EPYC 9V74) and 962,392 B/s (5b2f35a, the same EPYC 9V74 forty
# minutes later) - a 3.3x spread on one host type, so the rate belongs to the run and not to the host. Then three real
# transfers measured after that sizing: 188,083 B/s (37,240,477 of 39,458,110 bytes, curl exit 28, cut at the 198 s budget,
# gate ba1ac43), 245,081 B/s (39,458,110 bytes in 161 s, which completed and passed, gate ba1ac43) and 167,479 B/s
# (33,160,861 bytes, curl exit 28, main 7f88bf1). A floor of 200,000 B/s sat above two of the six and below four, and the two
# it sat above are exactly the two that redded: a budget derived from a rate the runner does not always deliver is a row that
# fails on arithmetic rather than on the tree (docs/DECISIONS.md entries 814 and 900). 150,000 B/s is below all six with
# 1.12x of margin over the slowest, and the budget below is still derived from it rather than chosen.
a5_floor_rate=${A5_FLOOR_RATE:-150000}
# A caller may raise the budget and may not lower it below what the artifact needs: the case below reads this value, and a
# round 120 handed in from outside is exactly the defect this entry is about (docs/DECISIONS.md entry 814).
ANYANDROID_FETCH_TOTAL=${ANYANDROID_FETCH_TOTAL:-$(fetch_budget_for "$apk_size" "$a5_floor_rate")}
export ANYANDROID_FETCH_TOTAL
obj_sha=06a8b171fae6662e86d771f4963cb1ab681b7a26eaf88f7cc3c9858c8e3d8bd2
obj_size=5685872

cache=${A5_CACHE:-${TMPDIR:-/tmp}/anyandroid-a5}
mkdir -p "$cache"
apk=$cache/de.blinkt.openvpn_225.apk

# The `skip()` helper is gone rather than kept: with the fetch outcomes failing, it had no caller left, and a skip path
# kept without a caller reads as though one still exists (docs/DECISIONS.md entry 814). `require_linux` still skips on a host
# that cannot run this row at all, which is the one skip that remains.
# The budget case, and it is arithmetic rather than a reading: for the pinned size and this row's floor rate, the budget the
# row hands the fetch must be at least the time that size needs at that rate. A round figure fails this on a host that moves
# at 292 KB/s, which is how a7da09e failed - the row was cut at 120 s with 89% of the artifact on disk (docs/DECISIONS.md
# entry 814).
a5_need=$(( (apk_size + a5_floor_rate - 1) / a5_floor_rate ))
if [ "$ANYANDROID_FETCH_TOTAL" -lt "$a5_need" ]; then
  echo "a5 sha256: FAILED: the budget is ${ANYANDROID_FETCH_TOTAL}s and $apk_size byte(s) at $a5_floor_rate B/s need ${a5_need}s, so a host at the floor rate could not finish the transfer"
  exit 1
fi
if [ $(( ANYANDROID_FETCH_TOTAL * a5_floor_rate )) -lt "$apk_size" ]; then
  echo "a5 sha256: FAILED: ${ANYANDROID_FETCH_TOTAL}s at $a5_floor_rate B/s carries $(( ANYANDROID_FETCH_TOTAL * a5_floor_rate )) byte(s) and the artifact is $apk_size, so the budget does not fit it"
  exit 1
fi
if [ $(( ANYANDROID_FETCH_TOTAL - a5_need )) -gt 0 ]; then
  echo "a5 sha256: the budget is ${ANYANDROID_FETCH_TOTAL}s, which carries $apk_size byte(s) at $a5_floor_rate B/s (${a5_need}s) with $(( ANYANDROID_FETCH_TOTAL - a5_need ))s to spare"
else
  echo "a5 sha256: the budget is ${ANYANDROID_FETCH_TOTAL}s, which is exactly what $apk_size byte(s) need at $a5_floor_rate B/s"
fi

# The case for no arrival at all: a stub curl that writes nothing and exits 28 takes the fetch to code 3, and the row must fail
# naming that no byte arrived rather than skipping, which is what it used to do (docs/DECISIONS.md entry 814).
if [ -z "${A5_SELFTEST:-}" ]; then
  empty_dir=$(mktemp -d)
  mkdir -p "$empty_dir/bin" "$empty_dir/cache"
  cat > "$empty_dir/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo "curl: (28) Operation timed out after 120000 milliseconds" >&2
exit 28
STUB
  chmod +x "$empty_dir/bin/curl"
  # The inner run is expected to fail, so errexit and the ERR trap are switched off around it and its status is read directly.
  set +e
  trap - ERR
  PATH="$empty_dir/bin:$PATH" A5_SELFTEST=1 A5_CACHE="$empty_dir/cache" \
    ANYANDROID_FETCH_CACHE="$empty_dir/cache" ANYANDROID_FETCH_ATTEMPTS=1 ANYANDROID_FETCH_TOTAL="$ANYANDROID_FETCH_TOTAL" \
    A5_URL="http://127.0.0.1:9/pinned.apk" bash "$0" > "$empty_dir/out" 2>&1
  empty_rc=$?
  set -e
  trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
  empty_out=$(cat "$empty_dir/out"; echo "exit=$empty_rc")
  case "$empty_out" in
    *"skipped"*)
      echo "a5 sha256: FAILED: a fetch that arrived with no bytes was skipped: $(printf '%s' "$empty_out" | tail -2 | tr '\n' ' ')"
      exit 1
      ;;
    *"no byte of the pinned APK arrived"*)
      echo "a5 sha256: a fetch that arrived with no bytes fails, naming that no byte arrived, and does not skip"
      ;;
    *)
      echo "a5 sha256: FAILED: a fetch that arrived with no bytes printed neither the skip line nor the no-arrival one: $(printf '%s' "$empty_out" | tail -2 | tr '\n' ' ')"
      exit 1
      ;;
  esac
  rm -rf "$empty_dir"
fi

# The case for the sentence, and it can fail for the reason it names. A stub `curl` earlier on PATH writes a partial file and
# exits 28 - the runner's own failure - and the row must say the transfer did not complete rather than that the pinned input
# changed. A stub on PATH rather than a changed URL, because the point is the row's classification and not the network: on this
# host the real curl would have worked, so only a stub makes the branch reachable (docs/DECISIONS.md entry 814).
if [ -z "${A5_SELFTEST:-}" ]; then
  selftest_dir=$(mktemp -d)
  mkdir -p "$selftest_dir/bin" "$selftest_dir/cache"
  cat > "$selftest_dir/bin/curl" <<'STUB'
#!/usr/bin/env bash
out="" prev=""
for a in "$@"; do [ "$prev" = "-o" ] && out=$a; prev=$a; done
[ -n "$out" ] && printf 'partial bytes' > "$out"
echo "curl: (28) Operation timed out after 120000 milliseconds" >&2
exit 28
STUB
  chmod +x "$selftest_dir/bin/curl"
  selftest_out=$(PATH="$selftest_dir/bin:$PATH" A5_SELFTEST=1 A5_CACHE="$selftest_dir/cache" \
    ANYANDROID_FETCH_CACHE="$selftest_dir/cache" ANYANDROID_FETCH_ATTEMPTS=1 ANYANDROID_FETCH_TOTAL="$ANYANDROID_FETCH_TOTAL" \
    A5_URL="http://127.0.0.1:9/pinned.apk" bash "$0" 2>&1 || true)
  case "$selftest_out" in
    *"changed under us"*)
      echo "a5 sha256: FAILED: a stub curl that wrote a partial and exited 28 was reported as a changed pinned input: $(printf '%s' "$selftest_out" | tail -2 | tr '\n' ' ')"
      exit 1
      ;;
    *"the transfer did not complete"*)
      echo "a5 sha256: a partial transfer is reported as a transfer that did not complete, and not as a changed pinned input"
      ;;
    *)
      echo "a5 sha256: FAILED: the stub curl's run printed neither the transfer sentence nor the changed-pin one: $(printf '%s' "$selftest_out" | tail -2 | tr '\n' ' ')"
      exit 1
      ;;
  esac
  rm -rf "$selftest_dir"
fi

if [ ! -f "$apk" ]; then
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "a5 sha256 apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    # 3 is the fetch saying no byte arrived at all. It used to skip here, which is what entries 688, 690 and 691 chose; entry 814
    # reverses them, because a skip and a row that never ran are the same line in a green gate (docs/DECISIONS.md entry 814).
    echo "a5 sha256 apk: FAILED: no byte of the pinned APK arrived - the fetch could not reach the artifact at all, so this row has not run; that says nothing about the pinned input, which this row has not compared, and the fetch's own reason is above"
    exit 1
  elif [ "$fetch_rc" -eq 4 ]; then
    # 4 is the fetch saying the bytes are still arriving: a partial on disk and the transfer stopped on curl's own exit. That is
    # not a changed pin, which is what this row used to call it - `came back as other bytes (exit 4), so the pinned input
    # changed under us` would send a reader hunting a supply-chain change that never happened. It fails, because a row that
    # could not fetch has not run, and it names the transfer rather than the pin (docs/DECISIONS.md entry 814).
    part_file=$(fetch_cache_dir)/$apk_sha.part
    part_bytes=0
    [ -f "$part_file" ] && part_bytes=$(stat -c%s "$part_file")
    echo "a5 sha256 apk: FAILED: the transfer did not complete - $part_bytes of $apk_size byte(s) arrived in the ${ANYANDROID_FETCH_TOTAL}s budget this row sized for ${a5_floor_rate} B/s, so the artifact is incomplete and the pinned input was not compared at all; the partial stays at $part_file, keyed by the pin, and a later run that reaches it resumes it from those bytes; the cache key in both workflows is one fixed key and a cache hit never re-saves, so a run below this budget fails visibly every time rather than growing the partial across runs"
    exit 1
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "a5 sha256 apk: FAILED: the fetch completed and the bytes are not the pinned APK (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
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
