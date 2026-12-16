#!/usr/bin/env bash
# A5 step 3: the real object loads on Linux against the shim built for its census (docs/DECISIONS.md entry 488).
#
# The step's sentence is that `libluanti.so` loads against a shim built from its own 818-name census, and that every one
# of those names comes back with a non-zero address. Two instruments, because each answers a question the other cannot:
# the load itself, which is the loader's own refusal path and needs a process that does not already need zlib to make a
# name disappear; and `scripts/a5-luanti-load.py`, which reads the relocation slots the loader wrote and is the only
# place a zero shows up. Each has a mutation that reddens it: an empty provider standing in for zlib makes the loader
# refuse and name a census symbol, and a provider that answers one name with address zero makes the slot read report it.
#
# The 184 must-work / 634 resolve-only split the plan states has no list in this tree - entry 273's neighbour says so
# outright, and nothing has produced one since - so this row does not assert a bucket it cannot name. It measures the
# stronger thing: all 818 resolve, and it prints which library each one landed in.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "a5 luanti load" "dlopens an Android ELF object against a Linux .so built by this row"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "a5 luanti load: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
luanti_sha=23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2
luanti_size=20555728
cxx_sha=39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd
cxx_size=1390752
census=crates/shim/census/luanti.symbols.txt
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
skip() { echo "a5 luanti load: skipped, $1 - the object was not loaded in this run"; exit 0; }

if [ ! -f "$apk" ]; then
  command -v curl >/dev/null 2>&1 || skip "curl is not on PATH and the APK is not cached at $apk"
  curl -sS -L --max-time 120 -o "$apk.part" "$url" || skip "the APK could not be fetched from $url"
  mv "$apk.part" "$apk"
fi
[ "$(sha256sum "$apk" | cut -d' ' -f1)" = "$apk_sha" ] ||
  { echo "a5 luanti load: the APK at $apk is not the pinned one, so the wrong bytes would have been loaded"; exit 1; }

objdir=$work/obj
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libluanti.so' 'lib/x86_64/libc++_shared.so' -d "$objdir"
luanti=$objdir/lib/x86_64/libluanti.so
cxx=$objdir/lib/x86_64/libc++_shared.so
[ "$(stat -c%s "$luanti")" = "$luanti_size" ] || { echo "a5 luanti load: libluanti.so is $(stat -c%s "$luanti") bytes, the pin says $luanti_size"; exit 1; }
[ "$(sha256sum "$luanti" | cut -d' ' -f1)" = "$luanti_sha" ] || { echo "a5 luanti load: libluanti.so does not match its pin"; exit 1; }
[ "$(stat -c%s "$cxx")" = "$cxx_size" ] || { echo "a5 luanti load: libc++_shared.so is $(stat -c%s "$cxx") bytes, the pin says $cxx_size"; exit 1; }
[ "$(sha256sum "$cxx" | cut -d' ' -f1)" = "$cxx_sha" ] || { echo "a5 luanti load: libc++_shared.so does not match its pin"; exit 1; }
echo "a5 luanti load: both objects out of the pinned APK, libluanti.so $luanti_size bytes sha256 $luanti_sha"

so=$work/libanyandroid_shim_luanti.so
SHIM_GUEST=luanti bash scripts/build-shim.sh "$so" | sed 's/^/a5 luanti load: /'

# The sonames the object asks for. The nine bionic ones are the shim, because on a device they are bionic and there is
# nothing on this host to forward to; `libz.so` is zlib, which this host has, so it is answered by the host's own.
nine=$work/nine
mkdir -p "$nine"
for n in libOpenSLES libdl libm libandroid liblog libGLESv2 libGLESv1_CM libc; do ln -s "$so" "$nine/$n.so"; done
zlib=""
for c in "$(ldconfig -p 2>/dev/null | awk '/libz\.so\.1 /{print $NF; exit}')" /lib/x86_64-linux-gnu/libz.so.1 /usr/lib/x86_64-linux-gnu/libz.so.1; do
  [ -n "$c" ] && [ -e "$c" ] && { zlib=$c; break; }
done
[ -n "$zlib" ] || { echo "a5 luanti load: this host has no zlib, and libluanti.so asks for libz.so, so nothing was loaded"; exit 1; }
ln -s "$zlib" "$nine/libz.so"
echo "a5 luanti load: the shim answers libc, libm, libdl, liblog, libandroid, libGLESv2, libGLESv1_CM and libOpenSLES; libz.so is $zlib"

# The load, and the slots the loader filled.
set +e
out=$(LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" python3 scripts/a5-luanti-load.py "$luanti" "$cxx" "$census" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  fail "the load or the slot read did not come back clean, and the lines above say which"
fi
expected="a5 luanti load: 818 names in the census, 818 resolved to a non-zero address, 0 to zero, 0 with no relocation, 0 of a kind this script cannot read"
grep -qxF "$expected" <<<"$out" || fail "the census was not measured name by name: expected \"$expected\""

# Mutation 1: one census name with nothing to answer it. zlib is the only answerer of its twelve names here, so an empty
# provider named libz.so takes them away; the loader must refuse, and the symbol it names must be one of the census's.
cat > "$work/empty.c" <<'C'
int a5_empty_provider;
C
cc -O2 -fPIC -shared -o "$work/libz.so" "$work/empty.c"
cat > "$work/load.c" <<'C'
#include <dlfcn.h>
#include <stdio.h>
int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (!dlopen(argv[1], RTLD_NOW)) { printf("refused: %s\n", dlerror()); return 2; }
    printf("loaded\n");
    return 0;
}
C
cc -O2 -o "$work/load" "$work/load.c" -ldl
missing=$work/missing
mkdir -p "$missing"
for n in libOpenSLES libdl libm libandroid liblog libGLESv2 libGLESv1_CM libc; do ln -s "$so" "$missing/$n.so"; done
cp "$work/libz.so" "$missing/libz.so"
set +e
out=$(LD_LIBRARY_PATH="$missing:$objdir/lib/x86_64" "$work/load" "$luanti" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -eq 0 ]; then
  fail "an object missing every zlib name still loaded, so this row cannot fail for the reason it names"
else
  named=$(sed -n 's/^refused: .*undefined symbol: \([A-Za-z0-9_]*\).*$/\1/p' <<<"$out")
  if [ -z "$named" ]; then
    fail "the loader refused without naming the symbol it could not find: $out"
  elif grep -qxF "$named" "$census"; then
    echo "a5 luanti load: mutation - with zlib answered by an empty object the loader refused and named $named, which is in the census"
  else
    fail "the loader named $named, which is not one of the census's names"
  fi
fi

# Mutation 2: one census name answered at address zero. The provider is preloaded, so it is in the scope ahead of zlib,
# and the load succeeds - which is exactly why a zero has to be read out of the slot rather than inferred from the load.
cat > "$work/zero.c" <<'C'
__asm__(".globl zError\n.set zError, 0\n");
C
cc -O2 -fPIC -shared -o "$work/libzeroprov.so" "$work/zero.c"
set +e
out=$(LD_PRELOAD="$work/libzeroprov.so" LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" \
  python3 scripts/a5-luanti-load.py "$luanti" "$cxx" "$census" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -eq 0 ]; then
  fail "a name answered at address zero passed, so the slot read cannot fail for the reason it names"
elif grep -qxF "a5 luanti load: zero: zError" <<<"$out"; then
  echo "a5 luanti load: mutation - a provider answering zError with address zero was reported as zero and refused"
else
  fail "the slot read did not report the name answered at zero: $out"
fi

if [ "$failures" -ne 0 ]; then
  echo "a5 luanti load: verdict - $failures check(s) failed"
  exit 1
fi
echo "a5 luanti load: libluanti.so loads against the shim built for its 818-name census, every name resolves to a non-zero address, and a missing name or a zero address is refused"
