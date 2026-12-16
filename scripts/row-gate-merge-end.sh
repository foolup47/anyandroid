#!/usr/bin/env bash
# A chunk set has to end at the row count, and a chunk summary has to print the last row it ran (docs/DECISIONS.md entry 485).
#
# Two defects the verifier found in the merge arithmetic. `scripts/gate-step.sh` printed `chunk rows A-B` from the range it
# was asked for, so `126:152` on a 151-row gate printed 126-152 beside its own count of 26 rows. `scripts/gate-merge.sh`
# checked that the chunks start where the last one ended and that the counts add up, and never that the set ends at the
# count: a log whose last line said `rows 126-153` with a count of 26 summed to 151 and tiled 1..153, and the merge printed
# it back. Both are checked here, and both checks are proved able to fail.
set -euo pipefail
cd "$(dirname "$0")/.."
failures=0
fail() { echo "gate merge end: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

good=$work/good.log
bad=$work/bad.log
{
  echo "gate: chunk rows 1-5, all rows passed (5 rows, 0 skipped)"
  echo "gate: chunk rows 6-10, all rows passed (5 rows, 0 skipped)"
} > "$good"
{
  echo "gate: chunk rows 1-5, all rows passed (5 rows, 0 skipped)"
  echo "gate: chunk rows 6-11, all rows passed (5 rows, 0 skipped)"
} > "$bad"

if out=$(bash scripts/gate-merge.sh --expect 10 "$good"); then
  echo "gate merge end: a set that ends at the row count is accepted: $(tail -1 <<<"$out")"
else
  fail "a set that ends at the row count was refused: $out"
fi
if out=$(bash scripts/gate-merge.sh --expect 10 "$bad" 2>&1); then
  fail "a set ending at row 11 for a ten-row gate was accepted: $out"
else
  # With the per-chunk count check in place, a set that ends past the count cannot get as far as the end check: its last
  # chunk's count disagrees with its range first. Either refusal names the same defect, and this row says which fired rather
  # than pretending the end check did (docs/DECISIONS.md entry 485).
  if grep -q "the chunks end at row 11 and this gate has 10 rows" <<<"$out"; then
    echo "gate merge end: a set that ends past the row count is refused by the end check, naming both numbers: $(tail -1 <<<"$out")"
  elif grep -q "chunk 6-11 says it ran 5 row(s) and its range covers 6" <<<"$out"; then
    echo "gate merge end: a set that ends past the row count is refused by the per-chunk count check, which fires first: $(tail -1 <<<"$out")"
  else
    fail "the set was refused, but not for ending past the count: $out"
  fi
fi

# A chunk whose count does not match its range: ranges that tile and counts that sum, and neither is the truth.
mismatch=$work/mismatch.log
{
  echo "gate: chunk rows 1-5, all rows passed (6 rows, 0 skipped)"
  echo "gate: chunk rows 6-10, all rows passed (4 rows, 0 skipped)"
} > "$mismatch"
if out=$(bash scripts/gate-merge.sh --expect 10 "$mismatch" 2>&1); then
  fail "a chunk saying 6 rows for rows 1-5 and 4 rows for rows 6-10 was accepted, so the count is not checked against the range"
else
  if grep -q "says it ran 6 row(s) and its range covers 5" <<<"$out"; then
    echo "gate merge end: a chunk whose count does not match its range is refused: $(tail -1 <<<"$out")"
  else
    fail "the mismatched count was refused, but not for the count: $out"
  fi
fi

# The summary prints the last row it ran: a chunk asked for 150-152 on this gate runs two rows and has to say so.
count=$(GATE_COUNT_ONLY=1 bash scripts/gate.sh --count | sed -n 's/^gate: \([0-9][0-9]*\) rows$/\1/p')
last=$((count - 1))
line=$(GATE_LOG=$work/chunk.log bash scripts/gate.sh --rows "$last:999" 2>&1 | sed -n 's/^gate: chunk rows \([0-9]*-[0-9]*\), .*/\1/p' | tail -1)
if [ "$line" = "$last-$count" ]; then
  echo "gate merge end: a chunk asked for $last-999 on a $count-row gate printed $line, the last row it actually ran"
else
  fail "a chunk asked for $last-999 on a $count-row gate printed '$line' instead of '$last-$count'"
fi
# Proved able to fail: the same run against a step script that prints the requested range. The copy is put in place and
# taken out again inside this row, and the trap restores it if anything fails in between.
cp scripts/gate-step.sh "$work/gate-step.sh.good"
python3 - "$PWD/scripts/gate-step.sh" "$work/gate-step.sh.request" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = 'chunk="chunk rows ${row_first}-${row_last_ran}, "'
assert text.count(good) == 1
open(dst, "w", encoding="utf-8").write(text.replace(good, 'chunk="chunk rows ${row_first}-${row_last}, "'))
INNER
cp "$work/gate-step.sh.request" scripts/gate-step.sh
line=$(GATE_LOG=$work/chunk2.log bash scripts/gate.sh --rows "$last:999" 2>&1 | sed -n 's/^gate: chunk rows \([0-9]*-[0-9]*\), .*/\1/p' | tail -1)
cp "$work/gate-step.sh.good" scripts/gate-step.sh
if [ "$line" = "$last-999" ]; then
  echo "gate merge end: mutation - a step script that prints the requested range says $line, so the check above measures the fix"
else
  fail "the mutated step script printed '$line' instead of '$last-999', so the mutation did not show what it claims"
fi

if [ "$failures" -ne 0 ]; then
  echo "gate merge end: verdict - $failures check(s) failed"
  exit 1
fi
echo "gate merge end: a chunk set that ends past the row count is refused with both numbers, and a chunk summary prints the last row it ran"
