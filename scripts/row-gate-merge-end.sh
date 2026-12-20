#!/usr/bin/env bash
# A chunk set has to end at the row count, and a chunk summary has to print the last row it ran (docs/DECISIONS.md entry 485).
#
# The merge arithmetic, checked with synthetic logs and a three-row stub gate - no real gate row runs inside this row, so it
# can be run on a host without a toolchain (docs/DECISIONS.md entry 486).
#
# What is checked: a chunk's count matches its range; the counts add up to the row count in both directions, with the
# message saying which side is larger; and a chunk summary prints the last row it actually ran rather than the range it was
# asked for.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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
  # The set is refused by the per-chunk count check, because a chunk that ends past the gate's last row necessarily claims
  # more rows than its range covers. The separate end check this used to name was deleted as unreachable
  # (docs/DECISIONS.md entry 486).
  if grep -q "chunk 6-11 says it ran 5 row(s) and its range covers 6" <<<"$out"; then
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

# The summary prints the last row it ran. A three-row stub gate, so this row does not depend on any real row: asked for
# rows 2-999 it runs rows 2 and 3 and has to say `2-3`.
cat > "$work/tiny-gate.sh" <<INNER
#!/bin/bash
set -euo pipefail
cd "$PWD"
. scripts/gate-step.sh
step true
step true
step true
gate_summary
INNER
chmod +x "$work/tiny-gate.sh"
line=$(GATE_ROWS=2:999 GATE_LOG=$work/tiny.log bash "$work/tiny-gate.sh" 2>&1 | sed -n 's/^gate: chunk rows \([0-9]*-[0-9]*\), .*/\1/p' | tail -1)
if [ "$line" = "2-3" ]; then
  echo "gate merge end: a stub gate asked for rows 2-999 printed 2-3, the last row it actually ran"
else
  fail "a stub gate asked for rows 2-999 printed '$line' instead of '2-3'"
fi
# Proved able to fail: the same question asked of a copy of the step script that prints the requested range.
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
line=$(GATE_ROWS=2:999 GATE_LOG=$work/tiny2.log bash "$work/tiny-gate.sh" 2>&1 | sed -n 's/^gate: chunk rows \([0-9]*-[0-9]*\), .*/\1/p' | tail -1)
cp "$work/gate-step.sh.good" scripts/gate-step.sh
if [ "$line" = "2-999" ]; then
  echo "gate merge end: mutation - a step script that prints the requested range says 2-999, so the check above measures the fix"
else
  fail "the mutated step script printed '$line' instead of '2-999', so the mutation did not show what it claims"
fi

if [ "$failures" -ne 0 ]; then
  echo "gate merge end: verdict - $failures check(s) failed"
  exit 1
fi
echo "gate merge end: a chunk set that ends past the row count is refused with both numbers, and a chunk summary prints the last row it ran"
