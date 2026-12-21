#!/usr/bin/env bash
# The block guard's own failure path, exercised on every run (docs/DECISIONS.md entry 700).
#
# A guard that nothing runs is a guard that rots: the entry-blocks row refuses a list scoped to nothing, and this row is
# what makes that refusal a thing CI sees rather than a sentence in an entry. Two checks, each able to fail alone:
#
#   1. A list of entries that carry no block of the requested kind must be refused, and the refusal must name the kind.
#      Entries 601 and 602 are used because they carry no log block; if either ever gains one this row reds rather than
#      passing on a premise that moved.
#   2. A list that does carry blocks of the requested kind must pass and must print the count, so the refusal above is
#      not simply "this row refuses everything".
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
work=target/entry-blocks-guard
mkdir -p "$work"
failures=0
fail() { echo "entry blocks guard: FAILED: $1"; failures=$((failures + 1)); }

log=${GATE_LOG:-target/gate.log}
[ -s "$log" ] || log=/dev/null

# 1. The refusal.
rc=0
python3 scripts/entry-blocks.py docs/DECISIONS.md "$log" --kind log --entry 601 --entry 602 > "$work/nothing.txt" 2>&1 || rc=$?
if [ "$rc" -eq 0 ]; then
  fail "a list of two entries that carry no log block passed, so the guard does not fire"
elif ! grep -q 'this list is scoped to nothing' "$work/nothing.txt"; then
  fail "the list was refused but not by the guard: $(tail -1 "$work/nothing.txt")"
elif ! grep -q 'carries a log block' "$work/nothing.txt"; then
  fail "the guard fired but did not name the kind it was asked for: $(grep 'scoped to nothing' "$work/nothing.txt")"
fi

# 2. The same run over entries that do carry log blocks passes and prints the count.
rc2=0
python3 scripts/entry-blocks.py docs/DECISIONS.md "$log" --kind log --entry 93 --entry 510 > "$work/blocks.txt" 2>&1 || rc2=$?
if [ "$rc2" -ne 0 ]; then
  fail "a list of entries that carry log blocks was refused, so the guard refuses more than a list scoped to nothing: $(tail -2 "$work/blocks.txt" | tr '\n' ' ')"
elif ! grep -q 'entry blocks checked: [1-9][0-9]* block(s) of kind log' "$work/blocks.txt"; then
  fail "the passing run did not print the count of blocks it checked, so the count is not a measurement: $(tail -1 "$work/blocks.txt")"
fi

echo "entry blocks guard: a list scoped to nothing is refused with the kind it asked for, and a list that carries blocks passes with its count printed"
if [ "$failures" -ne 0 ]; then echo "entry blocks guard: verdict - $failures check(s) failed"; exit 1; fi
