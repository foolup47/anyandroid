#!/usr/bin/env bash
# The input table in docs/NATIVE_SHIM_SPIKE.md agrees with the APK it describes (docs/DECISIONS.md entry 484).
#
# The defect: the table put the x86_64 digests in `lib/arm64-v8a/` paths, and the census and every run in that document
# are x86_64. A reader following the table fetched the wrong object and would have built a shim for the wrong architecture,
# and nothing in the gate would have noticed until the object failed to load. A table that is a claim about an artifact is
# checked against the artifact, so this row reads every row of the table, takes the named object out of the pinned APK, and
# compares path, digest and size. Two mutations prove it can fail: a flipped digest and a path moved to the other ABI.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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
    echo "a5 input table: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above" >&2
    exit 0
  fi
  echo "a5 input table: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above" >&2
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
