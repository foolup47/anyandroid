#!/usr/bin/env bash
# A5 step 5: a value that is the app's own, produced by the object's code over the object's own bytes (entry 491).
#
# Step 4 showed the pipeline carries a computation, but SHA-1("abc") is a value any implementation produces in one line.
# What A5 asks for is a value Java could not have produced, so this one is a function of the app: the object's own SHA-1,
# run over the object's own `.text` as it is mapped in memory - thirteen megabytes of Luanti's compiled code - and
# compared with `hashlib` over the same bytes read out of the APK by Python at the section's file offset. The value is not
# stored anywhere in the APK and it is not a constant anyone typed: it exists only if that object's code runs over that
# object's bytes.
#
# What this still does not establish is in the entry: a Java implementation holding the APK could compute the same number
# from the same bytes, so this is provenance of the app's code rather than a secret only the app knows, and the app itself
# still does not run.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
. "$(dirname "$0")/fetch.sh"
require_linux "a5 luanti own bytes" "loads an Android ELF object and hashes its mapped .text in a Linux process"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "a5 luanti own bytes: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$PWD

url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
luanti_sha=23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2
luanti_size=20555728
cxx_sha=39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
skip() { echo "a5 luanti own bytes: skipped, $1 - no digest of the object's own bytes was computed in this run"; exit 0; }

if [ ! -f "$apk" ]; then
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "a5 luanti own bytes apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 luanti own bytes apk: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above"
    exit 0
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "a5 luanti own bytes apk: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
    exit 1
  fi
fi
[ "$(sha256sum "$apk" | cut -d' ' -f1)" = "$apk_sha" ] ||
  { echo "a5 luanti own bytes: the APK at $apk is not the pinned one, so the wrong bytes would have been hashed"; exit 1; }

objdir=$work/obj
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libluanti.so' 'lib/x86_64/libc++_shared.so' -d "$objdir"
luanti=$objdir/lib/x86_64/libluanti.so
[ "$(stat -c%s "$luanti")" = "$luanti_size" ] || { echo "a5 luanti own bytes: libluanti.so is $(stat -c%s "$luanti") bytes, the pin says $luanti_size"; exit 1; }
[ "$(sha256sum "$luanti" | cut -d' ' -f1)" = "$luanti_sha" ] || { echo "a5 luanti own bytes: libluanti.so does not match its pin"; exit 1; }

so=$work/libanyandroid_shim_luanti.so
# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-a5-luanti-own-bytes-shim-build.log
if ! SHIM_GUEST=luanti bash scripts/build-shim.sh "$so" > "$shim_build" 2>&1; then
  echo "row-a5-luanti-own-bytes: the shim did not build, and its own words are:"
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
[ -n "$zlib" ] || { echo "a5 luanti own bytes: this host has no zlib and the object asks for libz.so, so nothing was called"; exit 1; }
ln -s "$zlib" "$nine/libz.so"

# The section's own numbers, from the object's section headers: where it is mapped, and where its bytes are in the file.
read -r text_vaddr text_offset text_size < <(python3 - "$luanti" <<'INNER'
import struct, sys
blob = open(sys.argv[1], "rb").read()
shoff = struct.unpack_from("<Q", blob, 0x28)[0]
shentsize = struct.unpack_from("<H", blob, 0x3A)[0]
shnum = struct.unpack_from("<H", blob, 0x3C)[0]
shstrndx = struct.unpack_from("<H", blob, 0x3E)[0]
sh = lambda i: struct.unpack_from("<IIQQQQIIQQ", blob, shoff + i * shentsize)
names_at = sh(shstrndx)[4]
def name(i):
    at = names_at + sh(i)[0]
    return blob[at:blob.index(b"\0", at)].decode()
for i in range(shnum):
    if name(i) == ".text":
        fields = sh(i)
        print("%#x %#x %d" % (fields[3], fields[4], fields[5]))
        break
INNER
)
[ -n "${text_size:-}" ] || { echo "a5 luanti own bytes: the object has no .text section, so there is nothing to hash"; exit 1; }
echo "a5 luanti own bytes: the object's .text is $text_size bytes, mapped at $text_vaddr and at file offset $text_offset"

cat > "$work/own.c" <<'C'
/* The object's own SHA-1 over the object's own bytes, read where the loader mapped them. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { printf("a5 luanti own bytes: the loader refused %s: %s\n", argv[1], dlerror()); return 2; }
    void *anchor = dlsym(h, argv[2]);
    if (!anchor) { printf("a5 luanti own bytes: the anchor %s is not in the object\n", argv[2]); return 3; }
    unsigned long long base = (unsigned long long)anchor - strtoull(argv[3], NULL, 0);
    unsigned long long vaddr = strtoull(argv[4], NULL, 0), size = strtoull(argv[5], NULL, 0);
    void (*ctor)(void *) = (void (*)(void *))dlsym(h, "_ZN4SHA1C1Ev");
    void (*addBytes)(void *, const char *, unsigned int) = (void (*)(void *, const char *, unsigned int))dlsym(h, "_ZN4SHA18addBytesEPKcj");
    void (*getDigest)(void *, unsigned char *) = (void (*)(void *, unsigned char *))dlsym(h, "_ZN4SHA19getDigestEPh");
    if (!ctor || !addBytes || !getDigest) {
        printf("a5 luanti own bytes: the object does not export SHA1's constructor, addBytes and getDigest together\n");
        return 4;
    }
    unsigned char ctx[512];
    memset(ctx, 0, sizeof ctx);
    ctor(ctx);
    const char *p = (const char *)(base + vaddr);
    unsigned long long left = size;
    while (left) {
        unsigned int chunk = left > 1000000ULL ? 1000000U : (unsigned int)left;
        addBytes(ctx, p, chunk);
        p += chunk;
        left -= chunk;
    }
    unsigned char digest[20];
    memset(digest, 0, sizeof digest);
    getDigest(ctx, digest);
    printf("a5 luanti own bytes: %s: %llu bytes from the object's image, object ", argv[6], size);
    for (int i = 0; i < 20; i++) printf("%02x", digest[i]);
    printf("\n");
    return 0;
}
C
cc -O2 -o "$work/own" "$work/own.c" -ldl

# The anchor's offset comes out of the object's own symbol table, not out of this script: the driver needs a definition's
# st_value to turn a symbol's address into the load address, and a number typed here would agree with the object until the
# day it did not, and nothing would redden (docs/DECISIONS.md entry 492).
anchor=$(python3 "$root/scripts/a5-luanti-own-symbol.py" --st-value "$luanti" _ZN4SHA1C1Ev) ||
  { echo "a5 luanti own bytes: the object does not define _ZN4SHA1C1Ev, so the load address cannot be computed"; exit 1; }
anchor_value=$(awk '{print $2}' <<<"$anchor")
case "$anchor_value" in
  0x0|"") echo "a5 luanti own bytes: the anchor's st_value is '$anchor_value', which cannot locate the object"; exit 1;;
  0x*) ;;
  *) echo "a5 luanti own bytes: the anchor's st_value is '$anchor_value', which is not a hex offset"; exit 1;;
esac
echo "a5 luanti own bytes: the anchor is $anchor, read from the object's own symbol table"

# The oracle: the same bytes, read out of the APK by Python, hashed by Python. Nothing here is a remembered value.
oracle=$(python3 - "$luanti" "$text_offset" "$text_size" <<'INNER'
import hashlib, sys
blob = open(sys.argv[1], "rb").read()
offset, size = int(sys.argv[2], 0), int(sys.argv[3], 0)
print(hashlib.sha1(blob[offset:offset + size]).hexdigest())
INNER
)

# One comparison, used by the real check and by the mutation.
compare() {  # compare <label> <vaddr> <size> <expected hex> [anchor value]
  local label=$1 vaddr=$2 size=$3 want=$4 anchor=${5:-$anchor_value} out got rc
  set +e
  out=$(cd "$objdir/lib/x86_64" && LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" \
    "$work/own" "$luanti" _ZN4SHA1C1Ev "$anchor" "$vaddr" "$size" "$label" 2>&1)
  rc=$?
  set -e
  printf '%s\n' "$out" | sed 's/^/  /'
  [ "$rc" -eq 0 ] || { echo "a5 luanti own bytes: the driver exited $rc for $label"; return 1; }
  got=$(sed -n 's/^a5 luanti own bytes: .*: [0-9]* bytes from the object.s image, object \([0-9a-f]\{40\}\)$/\1/p' <<<"$out" | tail -1)
  [ -n "$got" ] || { echo "a5 luanti own bytes: the driver printed no digest for $label"; return 1; }
  echo "a5 luanti own bytes: $label: object $got"
  echo "a5 luanti own bytes: $label: oracle $want"
  if [ "$got" = "$want" ]; then
    echo "a5 luanti own bytes: $label: MATCH"
    return 0
  fi
  echo "a5 luanti own bytes: $label: MISMATCH"
  return 1
}

compare "sha1 of the object's own .text" "$text_vaddr" "$text_size" "$oracle" ||
  fail "the object's own SHA-1 over its own .text is not the digest Python computes over the same bytes of the APK, so the value is not the app's"

# Proved able to fail: one byte further into the image is a different input, and it has to come back MISMATCH against the
# oracle for the section. Without this the match above is a print.
if compare "one byte into the section" "$((text_vaddr + 1))" "$((text_size - 1))" "$oracle"; then
  fail "a shifted window produced the section's digest, so this row cannot tell the app's value from any other"
else
  echo "a5 luanti own bytes: mutation - a window starting one byte later gave a different digest, so a wrong value is caught"
fi

# Proved able to fail: an anchor one byte off computes a load address one byte off, so the object's own bytes are then read
# from the wrong place and the digest has to come back MISMATCH. This is what makes the anchor load-bearing rather than
# decorative, and it is the check the typed constant never had.
if compare "anchor one byte off" "$text_vaddr" "$text_size" "$oracle" "$((anchor_value + 1))"; then
  fail "an anchor one byte off still produced the section's digest, so the load address this row computes is not being used"
else
  echo "a5 luanti own bytes: mutation - an anchor one byte off moved the window and the digest was refused, so the load address is load-bearing"
fi

if [ "$failures" -ne 0 ]; then
  echo "a5 luanti own bytes: verdict - $failures check(s) failed"
  exit 1
fi
echo "a5 luanti own bytes: the object's own SHA-1 over its own .text, as mapped, is the digest Python computes over the same bytes of the pinned APK, the anchor comes from the object's own symbol table, and a shifted window or a wrong anchor is caught"
