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
# outright, and nothing has produced one since - so this row does not assert a bucket it cannot name. It measures all
# 818 and prints which library each one landed in.
#
# What that count is not (docs/DECISIONS.md entry 489): the shim's exported set is generated from this same census, so
# "492 names resolve into the shim" is the generator read back to itself, and 93 of those 492 are trap stubs that would
# stop a caller with SIGILL. The row therefore reads `crates/shim/build.rs`'s own report - one verdict per name, and the
# census line it prints - and requires the loader's answer to agree with the intent name by name: an implemented or
# trapped name resolves into the shim, a guest name into a guest object, a host name into the shim or another library.
# The count of traps is printed in the row's own output, and a doctored report is refused.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
. "$(dirname "$0")/fetch.sh"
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
  # Three outcomes, not two: 3 is "the bytes never came", an environment, and skips; anything else is "the bytes came and
  # are not the pinned APK", a defect, and reds naming the code. This row red on both before, so a runner without a
  # network and a changed pin produced the same line (docs/DECISIONS.md entries 688, 690 and 691).
  fetch_rc=0
  fetch_pinned "a5 luanti load apk" "$url" "$apk" "$apk_sha" || fetch_rc=$?
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 luanti load apk: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above"
    exit 0
  elif [ "$fetch_rc" -ne 0 ]; then
    echo "a5 luanti load apk: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above"
    exit 1
  fi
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

# The shim's own account of what it meant to answer. build.rs writes one verdict per census name into the crate's OUT_DIR,
# so the file is found by the guest it was written for rather than by a path this row would have to keep in step.
report=""
for f in $(ls -t target/*/build/anyandroid-shim/*/out/exports-report.txt target/*/*/build/anyandroid-shim/*/out/exports-report.txt 2>/dev/null); do
  if [ "$(sed -n 2p "$f")" = "census-guest luanti" ]; then report=$f; break; fi
done
if [ -z "$report" ]; then
  fail "the shim's own report for the luanti guest was not found under target/, so the loader's answer cannot be compared with what the shim meant to answer"
  echo "a5 luanti load: verdict - $failures check(s) failed"
  exit 1
fi
echo "a5 luanti load: the shim's own report is $report, and its census line is: $(head -1 "$report")"

# The load, and the slots the loader filled.
set +e
out=$(LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" python3 scripts/a5-luanti-load.py "$luanti" "$cxx" "$census" "$so" "$report" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  fail "the load or the slot read did not come back clean, and the lines above say which"
fi
expected="a5 luanti load: 818 names in the census, 818 resolved to a non-zero address, 0 to zero, 0 with no relocation, 0 of a kind this script cannot read"
grep -qxF "$expected" <<<"$out" || fail "the census was not measured name by name: expected \"$expected\""
grep -qE '^a5 luanti load: [0-9]+ = [0-9]+ implemented \+ [0-9]+ forwarded \+ [0-9]+ trapped$' <<<"$out" ||
  fail "the shim's answer was not added up as implemented + forwarded + trapped, so the count is not reconciled with what the shim meant to answer"
grep -qE '^a5 luanti load: [0-9]+ of the [0-9]+ names the shim answers are trap stubs generated from this census$' <<<"$out" ||
  fail "the row did not say how many of the names the shim answers are traps, which is the number a caller would stop on"
if grep -q "^a5 luanti load: disagreement:" <<<"$out"; then
  fail "the loader's answer and the shim's own report disagree about who answers a name"
fi

# Mutation: one verdict in the shim's report changed, so a name the shim implements is said to be the guest's. The
# per-name check has to catch it and name the symbol; a check that only counted totals would not.
python3 - "$report" "$work/doctored-report.txt" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
lines = open(src, encoding="utf-8").read().splitlines()
for index, line in enumerate(lines):
    if line.startswith("implemented "):
        lines[index] = "guest " + line.split(" ", 1)[1]
        name = line.split(" ", 1)[1]
        break
else:
    raise SystemExit("the report states no implemented name")
open(dst, "w", encoding="utf-8").write("\n".join(lines) + "\n")
print(name)
INNER
doctored=$(python3 - "$report" <<'INNER'
import sys
for line in open(sys.argv[1], encoding="utf-8"):
    if line.startswith("implemented "):
        print(line.split(" ", 1)[1].strip())
        break
INNER
)
set +e
out=$(LD_LIBRARY_PATH="$nine:$objdir/lib/x86_64" python3 scripts/a5-luanti-load.py "$luanti" "$cxx" "$census" "$so" "$work/doctored-report.txt" 2>&1)
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  fail "a report calling an implemented name the guest's was accepted, so the per-name check cannot fail for the reason it names"
elif grep -q "^a5 luanti load: disagreement: the report says guest $doctored " <<<"$out"; then
  echo "a5 luanti load: mutation - a report calling $doctored the guest's was refused, and the line names it"
else
  fail "a doctored report was refused without naming $doctored: $out"
fi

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
  python3 scripts/a5-luanti-load.py "$luanti" "$cxx" "$census" "$so" "$report" 2>&1)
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
echo "a5 luanti load: libluanti.so loads against the shim built for its 818-name census, every name resolves to a non-zero address, the shim's answer is reconciled with the verdicts its own build wrote for those names, and a missing name, a zero address or a doctored verdict is refused"
