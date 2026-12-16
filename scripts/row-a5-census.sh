#!/usr/bin/env bash
# A5 step 2: the census is a claim about the pinned objects, and the objects decide it (docs/DECISIONS.md entry 484).
#
# `docs/NATIVE_SHIM_SPIKE.md` states 818 unique imported names over the two x86_64 objects - 758 from `libluanti.so`, 161
# from `libc++_shared.so`, 101 in both - and A5's step 3 builds a shim for exactly that set. A number in prose is a claim
# like any other, so this row reads the same objects out of the pinned APK, takes every undefined dynamic symbol, and
# compares. A mutation proves it can fail: a copy of the document with one number changed is refused.
set -euo pipefail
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
if [ ! -f "$apk" ]; then
  if ! command -v curl >/dev/null 2>&1; then
    echo "a5 census: skip - curl is not on PATH and the APK is not cached at $apk, so the census was not re-derived"
    exit 0
  fi
  if ! curl -sS -L --max-time 120 -o "$apk.part" "$url"; then
    rm -f "$apk.part"
    echo "a5 census: skip - the APK could not be fetched from $url and is not cached at $apk, so the census was not re-derived"
    exit 0
  fi
  mv "$apk.part" "$apk"
fi
if [ "$(sha256sum "$apk" | cut -d' ' -f1)" != "$apk_sha" ]; then
  echo "a5 census: the APK at $apk is not the pinned one, so the census was re-derived from the wrong bytes"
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
