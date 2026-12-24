#!/usr/bin/env bash
# A5 step 4: the pinned object's own SHA-1 over a fixed input, against an oracle computed in this row (entry 490).
#
# The step's sentence is that a released app's own x86_64 native code produces a value Java could not have produced. So
# this calls three functions the object exports - `SHA1::SHA1`, `SHA1::addBytes`, `SHA1::getDigest` - inside the loaded
# `libluanti.so`, over two fixed inputs, and compares each digest with Python's `hashlib` over the same bytes. The oracle
# is computed here rather than written down, because a remembered answer is a constant and a constant is not an oracle.
#
# Why this function and not the app's init: the object's 93 trapped names are all graphics, sensor and audio entry points,
# and `porting::osSpecificInit` is where a real app starts asking for them (docs/DECISIONS.md entries 489 and 490). A
# computation exercises none of them, which is why step 4 is a measurement of the pipeline rather than of the app.
#
# The caller's buffer is the caller's: the object's constructor writes into it and nothing here guesses its size. The row
# prints how much of the buffer the constructor touched, so the number in the log is a measurement rather than a struct
# definition read off a header.
#
# A digest that matches is only evidence if a digest that does not match would be caught, so the last check feeds the same
# comparison a changed input against the original oracle and requires it to say MISMATCH.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
. "$(dirname "$0")/fetch.sh"
require_linux "a5 luanti sha1" "loads an Android ELF object and calls its own code in a Linux process"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "a5 luanti sha1: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$PWD

url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
luanti_sha=23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2
luanti_size=20555728
cxx_sha=39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd
cxx_size=1390752
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
skip() { echo "a5 luanti sha1: skipped, $1 - no digest was computed in this run"; exit 0; }

if [ ! -f "$apk" ]; then
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "a5 luanti sha1 apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 luanti sha1 apk: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above"
    exit 0
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "a5 luanti sha1 apk: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
    exit 1
  fi
fi
[ "$(sha256sum "$apk" | cut -d' ' -f1)" = "$apk_sha" ] ||
  { echo "a5 luanti sha1: the APK at $apk is not the pinned one, so the wrong bytes would have been called"; exit 1; }

objdir=$work/obj
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libluanti.so' 'lib/x86_64/libc++_shared.so' -d "$objdir"
luanti=$objdir/lib/x86_64/libluanti.so
cxx=$objdir/lib/x86_64/libc++_shared.so
[ "$(stat -c%s "$luanti")" = "$luanti_size" ] || { echo "a5 luanti sha1: libluanti.so is $(stat -c%s "$luanti") bytes, the pin says $luanti_size"; exit 1; }
[ "$(sha256sum "$luanti" | cut -d' ' -f1)" = "$luanti_sha" ] || { echo "a5 luanti sha1: libluanti.so does not match its pin"; exit 1; }
[ "$(stat -c%s "$cxx")" = "$cxx_size" ] || { echo "a5 luanti sha1: libc++_shared.so is $(stat -c%s "$cxx") bytes, the pin says $cxx_size"; exit 1; }
[ "$(sha256sum "$cxx" | cut -d' ' -f1)" = "$cxx_sha" ] || { echo "a5 luanti sha1: libc++_shared.so does not match its pin"; exit 1; }
echo "a5 luanti sha1: libluanti.so $luanti_size bytes sha256 $luanti_sha, from the pinned APK"

so=$work/libanyandroid_shim_luanti.so
# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-a5-luanti-sha1-shim-build.log
if ! SHIM_GUEST=luanti bash scripts/build-shim.sh "$so" > "$shim_build" 2>&1; then
  echo "row-a5-luanti-sha1: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
nine=$work/nine
mkdir -p "$nine"
for n in libOpenSLES libdl libm libandroid liblog libGLESv2 libGLESv1_CM libc; do ln -s "$so" "$nine/$n.so"; done
zlib=""
for c in "$(ldconfig -p 2>/dev/null | awk '/libz\.so\.1 /{print $NF; exit}')" /lib/x86_64-linux-gnu/libz.so.1 /usr/lib/x86_64-linux-gnu/libz.so.1; do
  [ -n "$c" ] && [ -e "$c" ] && { zlib=$c; break; }
done
[ -n "$zlib" ] || { echo "a5 luanti sha1: this host has no zlib and the object asks for libz.so, so nothing was called"; exit 1; }
ln -s "$zlib" "$nine/libz.so"

cat > "$work/sha1.c" <<'C'
/* The caller's own buffer, the object's own constructor, addBytes and getDigest, and nothing else. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

#define CTX 512

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { printf("a5 luanti sha1: the loader refused %s: %s\n", argv[1], dlerror()); return 2; }
    void (*ctor)(void *) = (void (*)(void *))dlsym(h, "_ZN4SHA1C1Ev");
    void (*addBytes)(void *, const char *, unsigned int) = (void (*)(void *, const char *, unsigned int))dlsym(h, "_ZN4SHA18addBytesEPKcj");
    void (*getDigest)(void *, unsigned char *) = (void (*)(void *, unsigned char *))dlsym(h, "_ZN4SHA19getDigestEPh");
    void (*dtor)(void *) = (void (*)(void *))dlsym(h, "_ZN4SHA1D1Ev");
    if (!ctor || !addBytes || !getDigest) {
        printf("a5 luanti sha1: the object does not export SHA1's constructor, addBytes and getDigest together\n");
        return 3;
    }
    printf("a5 luanti sha1: dlsym found SHA1::SHA1, SHA1::addBytes and SHA1::getDigest%s\n",
           dtor ? ", and the destructor" : ", but no destructor");

    FILE *f = fopen(argv[2], "rb");
    if (!f) { printf("a5 luanti sha1: the input at %s could not be read\n", argv[2]); return 4; }
    static char data[2000000];
    size_t n = fread(data, 1, sizeof data, f);
    fclose(f);

    /* The buffer is the caller's and it is filled with a pattern first, so what the object writes can be counted. */
    unsigned char ctx[CTX];
    memset(ctx, 0x5a, sizeof ctx);
    ctor(ctx);
    size_t touched = 0;
    for (size_t i = 0; i < sizeof ctx; i++) if (ctx[i] != 0x5a) touched = i + 1;
    printf("a5 luanti sha1: the constructor wrote the first %zu bytes of the caller's %d-byte buffer\n", touched, CTX);

    /* In three pieces, so the object's own buffer boundary is crossed rather than passed over in one call. */
    size_t a = n / 3, b = n / 3;
    addBytes(ctx, data, (unsigned int)a);
    addBytes(ctx, data + a, (unsigned int)b);
    addBytes(ctx, data + a + b, (unsigned int)(n - a - b));
    unsigned char digest[20];
    memset(digest, 0, sizeof digest);
    getDigest(ctx, digest);
    if (dtor) dtor(ctx);
    printf("a5 luanti sha1: %s: %zu bytes in, object ", argv[3], n);
    for (int i = 0; i < 20; i++) printf("%02x", digest[i]);
    printf("\n");
    return 0;
}
C
cc -O2 -o "$work/sha1" "$work/sha1.c" -ldl

# Which object's definition each name is. Step 3 measured where names resolved; this row calls four of them, so it asks
# the same question of the names it calls rather than assuming they belong to the object (docs/DECISIONS.md entry 491).
own() {
  ( cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" \
      python3 "$root/scripts/a5-luanti-own-symbol.py" "$luanti" "$@" )
}
set +e
out=$(own _ZN4SHA1C1Ev _ZN4SHA18addBytesEPKcj _ZN4SHA19getDigestEPh _ZN4SHA1D1Ev 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
[ "$rc" -eq 0 ] || fail "the names this row calls are not all the object's own definitions, so a call would measure another object's code"
# Proved able to fail: a name the object only imports is not its own definition, and the check has to say so.
set +e
out=$(own malloc 2>&1)
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  fail "a name the object only imports passed as the object's own definition, so this check cannot fail for the reason it names"
else
  echo "a5 luanti sha1: mutation - malloc, which the object imports and does not define, was refused as the object's own definition"
fi

oracle() { python3 -c 'import hashlib, sys; print(hashlib.sha1(open(sys.argv[1], "rb").read()).hexdigest())' "$1"; }

# One comparison, used by the two real checks and by the mutation: prints both values, says MATCH or MISMATCH, and its
# exit status is the answer.
compare() {
  local label=$1 file=$2 want=$3 out got
  set +e
  out=$(cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" "$work/sha1" "$luanti" "$file" "$label" 2>&1)
  local rc=$?
  set -e
  printf '%s\n' "$out" | sed 's/^/  /'
  [ "$rc" -eq 0 ] || { echo "a5 luanti sha1: the driver exited $rc for $label"; return 1; }
  got=$(sed -n 's/^a5 luanti sha1: .*: [0-9]* bytes in, object \([0-9a-f]\{40\}\)$/\1/p' <<<"$out" | tail -1)
  [ -n "$got" ] || { echo "a5 luanti sha1: the driver printed no digest for $label"; return 1; }
  echo "a5 luanti sha1: $label: object $got"
  echo "a5 luanti sha1: $label: oracle $want"
  if [ "$got" = "$want" ]; then
    echo "a5 luanti sha1: $label: MATCH"
    return 0
  fi
  echo "a5 luanti sha1: $label: MISMATCH"
  return 1
}

printf 'abc' > "$work/abc.bin"
abc_oracle=$(oracle "$work/abc.bin")
compare 'sha1("abc")' "$work/abc.bin" "$abc_oracle" ||
  fail "the object's own SHA-1 over \"abc\" is not the digest computed here, so the call is not producing that hash"

python3 - "$work/million.bin" <<'INNER'
import sys
open(sys.argv[1], "wb").write(b"a" * 1000000)
INNER
million_oracle=$(oracle "$work/million.bin")
compare "sha1(1e6 x 'a')" "$work/million.bin" "$million_oracle" ||
  fail "the object's own SHA-1 over a million bytes is not the digest computed here"

# The constructor's footprint is a measurement, so it is checked rather than printed: at least one byte, and never past the
# buffer the caller gave. This is the row's evidence that the object wrote into the caller's memory at all.
footprint() {
  local out=$1 n buf
  n=$(sed -n "s/^a5 luanti sha1: the constructor wrote the first \([0-9]*\) bytes of the caller's \([0-9]*\)-byte buffer$/\1/p" <<<"$out" | tail -1)
  buf=$(sed -n "s/^a5 luanti sha1: the constructor wrote the first \([0-9]*\) bytes of the caller's \([0-9]*\)-byte buffer$/\2/p" <<<"$out" | tail -1)
  [ -n "$n" ] && [ -n "$buf" ] || return 1
  [ "$n" -ge 1 ] && [ "$n" -le "$buf" ] || return 1
  echo "$n of $buf"
}
set +e
out=$(cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" "$work/sha1" "$luanti" "$work/abc.bin" 'sha1("abc")' 2>&1)
set -e
if got=$(footprint "$out"); then
  echo "a5 luanti sha1: the constructor's footprint, $got bytes, is inside the caller's buffer"
else
  fail "the constructor's footprint was not a number between one and the caller's buffer size: $out"
fi
# Proved able to fail: two copies of the driver, one reporting no footprint at all and one reporting past the buffer.
for lie in zero past; do
  cp "$work/sha1.c" "$work/lying.c"
  case "$lie" in
    zero) sed -i 's/, touched, CTX);/, (size_t)0, CTX);/' "$work/lying.c"; want='(size_t)0, CTX);' ;;
    past) sed -i 's/, touched, CTX);/, (size_t)CTX + 1, CTX);/' "$work/lying.c"; want='(size_t)CTX + 1, CTX);' ;;
  esac
  # The guard names the lie it is building, so a sed swapped between the two is caught here rather than by the footprint
  # check downstream (docs/DECISIONS.md entry 492).
  grep -qF "$want" "$work/lying.c" ||
    fail "the footprint mutation for $lie did not put '$want' in the driver, so it proves nothing"
  if grep -qF "touched, CTX);" "$work/lying.c"; then
    fail "the driver copy for $lie still reports the real footprint as well, so the lie is not what the check sees"
  fi
  cc -O2 -o "$work/lying" "$work/lying.c" -ldl
  set +e
  out=$(cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" "$work/lying" "$luanti" "$work/abc.bin" "lying $lie" 2>&1)
  set -e
  if footprint "$out" >/dev/null; then
    fail "a driver reporting a footprint of $lie passed the footprint check"
  else
    echo "a5 luanti sha1: mutation - a driver reporting a footprint of $lie was refused"
  fi
done

# Proved able to fail: the same call over a changed input, compared against the oracle for the original, has to come back
# MISMATCH. Without this the comparison above is a print, not a check.
cp "$work/abc.bin" "$work/changed.bin"
python3 - "$work/changed.bin" <<'INNER'
import sys
data = bytearray(open(sys.argv[1], "rb").read())
data[0] ^= 0x01
open(sys.argv[1], "wb").write(bytes(data))
INNER
if compare 'sha1(one byte changed)' "$work/changed.bin" "$abc_oracle"; then
  fail "a changed input produced the digest of the original, so this row cannot tell a right digest from a wrong one"
else
  echo "a5 luanti sha1: mutation - one byte changed in the input made the object's digest differ from the oracle for the original, so a wrong digest is caught"
fi

if [ "$failures" -ne 0 ]; then
  echo "a5 luanti sha1: verdict - $failures check(s) failed"
  exit 1
fi
echo "a5 luanti sha1: the pinned object's own SHA-1 over two fixed inputs agrees with an oracle computed here, the names called are the object's own definitions, the constructor's footprint is inside the caller's buffer, and a changed input or a false footprint is refused"
