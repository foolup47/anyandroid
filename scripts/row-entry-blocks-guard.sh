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
#      not simply "this row refuses everything". This check does not read the CI log: it builds the log it needs from the
#      lines the two entries quote, so it tests the guard rather than which rows the host happened to run. It read the CI
#      log until entry 704, and on Windows - where the log does not carry those lines - it failed for that reason alone:
#      the first Windows gate run in ten days found it.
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

# 2. The same run over entries that do carry log blocks passes and prints the count, against a log built from those
# blocks' own lines rather than against this job's log: the check is the guard's, not the runner's.
synthetic=$work/synthetic.log
rm -f "$synthetic"
rc2=0
# Entry 497 is in the log as well as the two entries the check names: its block carries the line a supersession for
# entry 147 is checked against, and without it that supersession cannot be judged here and two declared exceptions are
# refused - a check about the guard turning into a check about which entries happen to be in the log (entry 704).
# Only entry 147's declaration is judged here: this row builds a log from three entries' blocks to test the guard, and the
# correction that makes 147's exception legal is in that log while any later declaration's is not. The real file is judged
# against the gate's own log, which is the pass that can hold every correction (docs/DECISIONS.md entry 713).
python3 scripts/entry-blocks-synthetic-log.py docs/DECISIONS.md --kind log --entry 93 --entry 510 --entry 497 \
  > "$synthetic" 2> "$work/synthetic.err" || rc2=$?
if [ "$rc2" -ne 0 ]; then
  fail "the log this row builds from the blocks themselves could not be built: $(tail -1 "$work/synthetic.err")"
elif [ ! -s "$synthetic" ]; then
  fail "the log built from the blocks is empty, so a passing check against it would prove nothing"
elif [ "$(grep -c 'contributed' "$work/synthetic.err")" -ne 3 ]; then
  fail "the built log does not report one contribution per entry, so it does not show what it took: $(cat "$work/synthetic.err")"
elif ! grep -q 'entry 93 contributed [1-9][0-9]* line(s)' "$work/synthetic.err" \
  || ! grep -q 'entry 510 contributed [1-9][0-9]* line(s)' "$work/synthetic.err"; then
  fail "one of the two entries contributed no line to the built log, so it does not contain what it claims: $(cat "$work/synthetic.err")"
fi
rc2=0
grep -v '^#\|^$' scripts/entry-block-supersessions.txt | awk -F'\t' '$1 == 147' > "$work/sup147.txt"
python3 scripts/entry-blocks.py docs/DECISIONS.md "$synthetic" --kind log --supersessions "$work/sup147.txt" --entry 93 --entry 510 > "$work/blocks.txt" 2>&1 || rc2=$?
if [ "$rc2" -ne 0 ]; then
  fail "a list of entries that carry log blocks was refused, so the guard refuses more than a list scoped to nothing: $(tail -2 "$work/blocks.txt" | tr '\n' ' ')"
elif ! grep -q 'entry blocks checked: [1-9][0-9]* block(s) of kind log' "$work/blocks.txt"; then
  fail "the passing run did not print the count of blocks it checked, so the count is not a measurement: $(tail -1 "$work/blocks.txt")"
fi
echo "entry blocks guard: the passing run's log was built from the blocks themselves, $(wc -l < "$synthetic") line(s) from entries 93, 510 and 497, so it does not depend on which rows the host ran"

echo "entry blocks guard: a list scoped to nothing is refused with the kind it asked for, and a list that carries blocks passes with its count printed"
if [ "$failures" -ne 0 ]; then echo "entry blocks guard: verdict - $failures check(s) failed"; exit 1; fi
