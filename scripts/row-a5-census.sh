#!/usr/bin/env bash
# A5 step 2: the census is a claim about the pinned objects, and the objects decide it (docs/DECISIONS.md entry 484).
#
# `docs/NATIVE_SHIM_SPIKE.md` states 818 unique imported names over the two x86_64 objects - 758 from `libluanti.so`, 161
# from `libc++_shared.so`, 101 in both - and A5's step 3 builds a shim for exactly that set. A number in prose is a claim
# like any other, so this row reads the same objects out of the pinned APK, takes every undefined dynamic symbol, and
# compares. A mutation proves it can fail: a copy of the document with one number changed is refused.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "a5 census: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
doc=docs/NATIVE_SHIM_SPIKE.md
# The APK is a step of its own: fetched, retried once, and checked against the pin before this row reads it, so a flaky
# download costs seconds and one clear line instead of a red row (docs/DECISIONS.md entry 539).
# The fetch's exit status says which failure this was: 3 is "the bytes never came", an environment, and skips; anything
# else is "the bytes came and are not the pinned APK", a defect, and reds. Collapsing the two reds a runner without a
# network and hides a changed pin behind the same line (docs/DECISIONS.md entries 688 and 690).
fetch_rc=0
apk=$(bash scripts/a5-apk.sh) || fetch_rc=$?
if [ "$fetch_rc" -ne 0 ]; then
  # The captured text first, then the row's own line: a diagnostic that went into the capture would otherwise be
  # printed by nobody, which is the shape this step exists to remove (docs/DECISIONS.md entry 539).
  printf '%s\n' "$apk" >&2
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 census: skipped unexpectedly (environment): the pinned APK could not be fetched, which is an environment; the fetch's own reason is above" >&2
    exit 0
  fi
  echo "a5 census: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above" >&2
  exit 1
fi

if out=$(python3 scripts/a5-census.py "$apk" "$doc"); then
  printf '%s\n' "$out"
else
  printf '%s\n' "$out"
  fail "the document's census is not the one the objects give"
fi

python3 - "$doc" "$work/changed.md" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
assert text.count("818 unique names") == 1
open(dst, "w", encoding="utf-8").write(text.replace("818 unique names", "819 unique names"))
INNER
if python3 scripts/a5-census.py "$apk" "$work/changed.md" >"$work/changed.out" 2>&1; then
  fail "a document claiming 819 unique names passed, so this row cannot fail for the reason it names"
else
  echo "a5 census: mutation - a document claiming 819 unique names was refused, so a census that drifts is caught"
fi

if [ "$failures" -ne 0 ]; then
  echo "a5 census: verdict - $failures check(s) failed"
  exit 1
fi
echo "a5 census: the document's 818 names (758 libluanti.so, 161 libc++_shared.so, 101 shared) are the ones the pinned objects import, and a drifted count is refused"
