#!/usr/bin/env bash
# The input table in docs/NATIVE_SHIM_SPIKE.md agrees with the APK it describes (docs/DECISIONS.md entry 484).
#
# The defect: the table put the x86_64 digests in `lib/arm64-v8a/` paths, and the census and every run in that document
# are x86_64. A reader following the table fetched the wrong object and would have built a shim for the wrong architecture,
# and nothing in the gate would have noticed until the object failed to load. A table that is a claim about an artifact is
# checked against the artifact, so this row reads every row of the table, takes the named object out of the pinned APK, and
# compares path, digest and size. Two mutations prove it can fail: a flipped digest and a path moved to the other ABI.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "a5 input table: FAILED: $1"; failures=$((failures + 1)); }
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
    echo "a5 input table: skip - curl is not on PATH and the APK is not cached at $apk, so the table was not checked"
    exit 0
  fi
  if ! curl -sS -L --max-time 120 -o "$apk.part" "$url"; then
    rm -f "$apk.part"
    echo "a5 input table: skip - the APK could not be fetched from $url and is not cached at $apk, so the table was not checked"
    exit 0
  fi
  mv "$apk.part" "$apk"
fi
if [ "$(sha256sum "$apk" | cut -d' ' -f1)" != "$apk_sha" ]; then
  echo "a5 input table: the APK at $apk is not the pinned one, so the table was checked against the wrong bytes"
  exit 1
fi

if out=$(python3 scripts/a5-input-table.py "$doc" "$apk"); then
  printf '%s\n' "$out"
  echo "a5 input table: every row of the table is what the pinned APK carries"
else
  printf '%s\n' "$out"
  fail "the input table disagrees with the APK"
fi

# Mutation 1: one digit of one digest changed.
python3 - "$doc" "$work/flipped.md" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = "23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2"
assert text.count(good) == 1
open(dst, "w", encoding="utf-8").write(text.replace(good, "23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b3"))
INNER
if python3 scripts/a5-input-table.py "$work/flipped.md" "$apk" >"$work/flipped.out" 2>&1; then
  fail "a table with one digest digit changed passed, so the check cannot fail for the reason it names"
else
  echo "a5 input table: mutation - a table with one digest digit changed was refused, so a wrong digest is caught"
fi

# Mutation 2: a row's path moved to the other ABI, which is the defect this row exists for.
python3 - "$doc" "$work/relabelled.md" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = "| `lib/x86_64/libluanti.so` | x86_64 |"
assert text.count(good) == 1
open(dst, "w", encoding="utf-8").write(text.replace(good, "| `lib/arm64-v8a/libluanti.so` | x86_64 |"))
INNER
if python3 scripts/a5-input-table.py "$work/relabelled.md" "$apk" >"$work/relabelled.out" 2>&1; then
  fail "a table that puts the x86_64 digest under the arm64-v8a path passed, so the defect this row exists for is not caught"
else
  echo "a5 input table: mutation - a row whose digest is x86_64 but whose path says arm64-v8a was refused, which is the defect this row exists for"
fi

if [ "$failures" -ne 0 ]; then
  echo "a5 input table: verdict - $failures check(s) failed"
  exit 1
fi
echo "a5 input table: every row of the spike's input table matches the pinned APK, and a wrong digest or a path from the other ABI is refused"
