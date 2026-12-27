#!/bin/bash
# Does every row the gate runs get its own fault record, and does this case leave the gate it runs under untouched?
#
# The defect: both workflows set one ANYANDROID_FAULT_LOG for the whole job, and the gate's record line reads the first line of
# that file. On the 801 Windows run five dying rows printed the same `first line`, with the byte size growing 325551, 325551,
# 326250, 327826, 330216 - one death's first line reported five times, beside four deaths that were never shown
# (docs/DECISIONS.md entry 815). This row runs two steps that each write a record and die, and requires two files, each holding
# only its own record, with the gate's line naming the file it read.
#
# The second half is that a case must not leak into the gate it runs under: the nested run gets its own log, so its deliberate
# failures are not three `==== FAILED (exit 1):` lines in a green gate's log, and it clears GATE_ROWS as well as GATE_ORDINALS,
# so an inherited range cannot defer the steps it needs to run (docs/DECISIONS.md entry 816).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The row carries a row range in its own environment on purpose. `scripts/gate.sh` runs its rows from a loop and exports no
# range, but a range in the environment reaches every child, and the nested run below is a child: with GATE_ROWS set and not
# cleared, its two steps were deferred by the inherited range and four assertions here went red. Setting it here makes that
# the case's own subject rather than something a reader has to imagine (docs/DECISIONS.md entry 816).
export GATE_ROWS=166:198
nested=$work/nested-gate.log
nested_out=$work/nested.out
# How long the gate's own log was when this row started: the leak assertion at the end compares against this rather than
# against a path of the row's own invention (docs/DECISIONS.md entry 816).
outer_lines=0
[ -n "${GATE_LOG:-}" ] && [ -f "$GATE_LOG" ] && outer_lines=$(wc -l < "$GATE_LOG" | tr -d ' ')
failures=0
fail() { echo "gate fault per row: FAILED: $1"; failures=$((failures + 1)); }
(
  GATE_LOG=$nested
  RUNNER_TEMP=$work
  # This is a nested run, not one of the gate's rows: it prints no ordinal, so a shipment check that reads the log's ordinals
  # sees only the gate's own rows (docs/DECISIONS.md entry 745). The range goes with it: GATE_ROWS is what the gate itself
  # reads to select rows, and a nested run that inherits one is a run that can silently do nothing.
  unset GATE_ORDINALS GATE_ROWS
  . scripts/gate-step.sh
  step bash -c 'printf "%s\n" "death one: read of address 0x28" > "$ANYANDROID_FAULT_LOG"; exit 1'
  step bash -c 'printf "%s\n" "death two: write of address 0x280" > "$ANYANDROID_FAULT_LOG"; exit 1'
) > "$nested_out" 2>&1

# The log the gate gave this row must be untouched by the nested run, and this is checked before anything else so that the
# regression it names is the one it reports. `$GATE_LOG` is exported by `scripts/gate.sh`; the assertion this replaces read a
# path the row invented, so it could not fire because of the gate's log at all (docs/DECISIONS.md entry 816). The count is
# taken at the top of the row: the gate appends to that log after a row returns, not while it runs, so a row that finds the
# count changed is a row something wrote under.
if [ -n "${GATE_LOG:-}" ]; then
  if [ "$nested" = "$GATE_LOG" ]; then
    fail "the nested run's log is the gate's own log, $GATE_LOG, so its three deliberate failures were written into it"
  fi
  after=0
  [ -f "$GATE_LOG" ] && after=$(wc -l < "$GATE_LOG" | tr -d ' ')
  if [ "$after" != "$outer_lines" ]; then
    fail "something wrote into the gate's own log, $GATE_LOG: $outer_lines line(s) before this row ran, $after after"
  fi
fi
files=$(find "$work" -maxdepth 1 -name 'fault-*.log' | sort)
count=$(printf '%s\n' "$files" | grep -c . || true)
if [ "$count" != 2 ]; then
  fail "two dying steps left $count fault file(s) under the job's directory, not 2: $(printf '%s ' $files)"
fi
one=$(grep -l 'death one' $files 2>/dev/null || true)
two=$(grep -l 'death two' $files 2>/dev/null || true)
if [ -z "$one" ] || [ -z "$two" ]; then
  fail "the two records are not in two files: 'death one' is in '${one:-nowhere}' and 'death two' in '${two:-nowhere}'"
elif [ "$one" = "$two" ]; then
  fail "both deaths wrote one file, $one - which is the defect this row exists for"
fi
if [ -n "$one" ] && grep -q 'death two' "$one"; then
  fail "the file that holds 'death one' also holds 'death two', so the records are shared"
fi
if [ -n "$two" ] && grep -q 'death one' "$two"; then
  fail "the file that holds 'death two' also holds 'death one', so the records are shared"
fi
# The gate's own line has to name the file it read, and the first line it prints has to be that row's record rather than
# whichever death came first in the job.
records=$(grep -c '^fault record: ' "$nested" || true)
if [ "$records" != 2 ]; then
  fail "the gate printed $records fault-record line(s) for two dying rows, not 2"
fi
for path in "$one" "$two"; do
  [ -n "$path" ] || continue
  if ! grep -q "^fault record: $path (from " "$nested"; then
    fail "the gate's record line does not name $path, so a reader cannot tell which row's record it read"
  fi
done
# The line says how much of the file it is showing: one death is `one line`, and a file carrying more is counted rather than
# reported as though its first line were the whole record (docs/DECISIONS.md entry 815).
if ! grep -q '^fault record: .*one line: death one: read of address 0x28$' "$nested"; then
  fail "the gate's record line does not say the file holds one line and print it: $(grep '^fault record: ' "$nested" | head -2 | paste -sd' | ' -)"
fi
# A record left by an earlier run of the same row on the same host is not this run's record: the gate removes the file before
# the row starts, and this proves it by writing one there and running the same step again.
if [ -n "$one" ]; then
  printf '%s\n' 'stale record from an earlier run of this row' > "$one"
  (
    GATE_LOG=$nested
    RUNNER_TEMP=$work
    unset GATE_ORDINALS GATE_ROWS
    . scripts/gate-step.sh
    step bash -c 'printf "%s\n" "death one: read of address 0x28" > "$ANYANDROID_FAULT_LOG"; exit 1'
  ) >> "$nested_out" 2>&1
  if grep -q 'stale record from an earlier run' "$one"; then
    fail "the gate reported a record left by an earlier run of the same row: $one still holds it"
  fi
  if ! grep -q 'death one' "$one"; then
    fail "the gate removed the row's own record along with the stale one: $one holds no 'death one'"
  fi
fi
# The two sentences that fix the original symptom, each driven here because they are the ones a reader assumes are proved
# beside the one that is: a file carrying several deaths must be counted rather than reported as one, and a file carrying
# none must say so rather than print nothing. Both are reads of a file, so neither needs a gate or a nested run
# (docs/DECISIONS.md entry 815).
many=$work/many.log
printf '%s\n' 'death a: read of address 0x28' 'death b: write of address 0x280' > "$many"
out=$(ANYANDROID_FAULT_LOG="$many" bash scripts/fault-record.sh)
case "$out" in
  *"2 line(s), and this is the first of them: death a: read of address 0x28"*) : ;;
  *) fail "a file with two records was not counted and its first line not printed: $out" ;;
esac
# And the whole record is printed, not just its first line: the second line is the one a reader needs when a file holds more
# than one fault, and a summary that stops at the first cannot say what the others are (docs/DECISIONS.md entry 819).
case "$out" in
  *"  death b: write of address 0x280"*) : ;;
  *) fail "a file with two records printed only the first: $out" ;;
esac
empty=$work/empty.log
: > "$empty"
out=$(ANYANDROID_FAULT_LOG="$empty" bash scripts/fault-record.sh)
case "$out" in
  *"is empty, so the handler wrote no record for this row"*) : ;;
  *) fail "an empty file was not reported as holding no record: $out" ;;
esac
# Nothing the nested run did may appear in the log of the gate this row runs under. Three deliberate `==== FAILED (exit 1):`
# lines in a green gate's log are a landmine for the first check that greps a shipped log for `==== FAILED`, and a reader's
# first impression of a green gate (docs/DECISIONS.md entry 816). So the failures have to be in the file this row captured and
# nowhere else: the gate tees a row's stdout into its log, and a line that is in a file is not on that stdout.
captured=$(grep -c '^==== FAILED' "$nested_out" || true)
if [ "$captured" != 3 ]; then
  fail "the nested run's three deliberate failures are not in the file this row captured: $captured line(s) of '==== FAILED'"
fi
# And the log the gate actually gave this row must be untouched. It is `$GATE_LOG`, exported by `scripts/gate.sh`, and the
# assertion this replaces read a path the row invented - so it could not fire because of the gate's log, only because of its
# own (docs/DECISIONS.md entry 816). The count is taken at the top of the row, before anything runs: the gate appends to that
# log after a row returns, not during it, so a row that finds the count changed is a row something wrote under.
if [ -n "${GATE_LOG:-}" ]; then
  if [ "$nested" = "$GATE_LOG" ]; then
    fail "the nested run's log is the gate's own log, $GATE_LOG, so its three deliberate failures were written into it"
  fi
  after=0
  [ -f "$GATE_LOG" ] && after=$(wc -l < "$GATE_LOG" | tr -d ' ')
  if [ "$after" != "$outer_lines" ]; then
    fail "something wrote into the gate's own log, $GATE_LOG: $outer_lines line(s) before this row ran, $after after"
  fi
fi
if [ "$failures" != 0 ]; then
  # The nested run's output is printed only here: on success it is a case's own noise, and the gate's log is what a reader
  # reads a green run through.
  sed 's/^/  nested: /' "$nested_out"
  echo "gate fault per row: $failures assertion(s) failed"
  exit 1
fi
echo "gate fault per row: two dying rows left two records, each in its own file, a stale one was removed before the row ran, and the nested run left nothing in the gate's log"
