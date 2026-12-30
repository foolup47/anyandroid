#!/usr/bin/env bash
# The chunked gate instrument, tested on itself (docs/DECISIONS.md entry 466).
#
# The behaviour this row exists for: a full pass outlasts the call limit where a bundle is cut, so the rows are selected
# by range and the chunk summaries are merged into one line. Every sentence in that arrangement is checked here against
# a run, and each check is proved able to fail by a mutation of the thing it checks - a selector that ran every row, and
# a merge that accepted a gap. A check that cannot fail is the defect this repository keeps finding
# (docs/DECISIONS.md entry 285 and the entries it names).
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
set -Euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
fail() {
  echo "gate-chunks: FAILED: $*"
  failures=$((failures + 1))
}
ok() {
  echo "gate-chunks: ok: $*"
}

# A harness over the real scripts/gate-step.sh: five rows whose only effect is a line, so what ran is visible in the
# output rather than inferred from a counter.
harness() {
  local steps=$1 out=$2 src=${3:-scripts/gate-step.sh}
  case "$src" in /*) ;; *) src="$PWD/$src";; esac
  {
    echo '#!/usr/bin/env bash'
    echo 'set -uo pipefail'
    echo "export GATE_LOG=$work/harness.log"
    echo ". $src"
    local i
    for i in $(seq 1 "$steps"); do
      echo "step sh -c 'echo row-$i'"
    done
    echo 'gate_summary'
  } > "$work/harness.sh"
  # A copy of the shared sentence file beside the copy of the step script: a mutated step script in a temp directory
  # resolves its siblings from its own path, and without this it would source nothing and the harness would die for a
  # reason the case does not measure (docs/DECISIONS.md entry 894).
  cp scripts/gate-sentence.sh "$work/" 2>/dev/null || true
  bash "$work/harness.sh" > "$out" 2>&1
}

# 1. A range runs its rows and only its rows.
GATE_ROWS=2:3 harness 5 "$work/range.out"
if grep -qx 'row-2' "$work/range.out" && grep -qx 'row-3' "$work/range.out"; then
  ok "GATE_ROWS=2:3 ran rows 2 and 3"
else
  fail "GATE_ROWS=2:3 did not run rows 2 and 3: $(tr '\n' '|' < "$work/range.out")"
fi
if grep -qxE 'row-(1|4|5)' "$work/range.out"; then
  fail "GATE_ROWS=2:3 also ran a row outside the range"
else
  ok "GATE_ROWS=2:3 ran no row outside the range"
fi
# The same harness with the selector mutated to accept every row: the two checks above would both fail, which is what
# makes them checks rather than descriptions.
sed -e 's/\[ "$seen" -ge "$row_first" \] || return 1/:/' \
    -e 's/\[ "$row_last" = 0 \] || \[ "$seen" -le "$row_last" \]/:/' \
    scripts/gate-step.sh > "$work/gate-step-mutant.sh"
if cmp -s scripts/gate-step.sh "$work/gate-step-mutant.sh"; then
  fail "the selector mutation changed nothing, so the check above is not proved able to fail"
else
  GATE_ROWS=2:3 harness 5 "$work/mutant.out" "$work/gate-step-mutant.sh"
  if grep -qx 'row-1' "$work/mutant.out"; then
    ok "with the selector mutated to accept every row the harness runs row-1, so the range checks above can fail"
  else
    fail "the mutated selector still excluded row-1, so the range checks are not proved able to fail"
  fi
fi
# 2. The chunk summary says which range it covered, and counts only the rows it ran.
if grep -qx 'gate: chunk rows 2-3, all rows passed (2 rows, 0 skipped)' "$work/range.out"; then
  ok "the chunk summary names its range and counts the two rows it ran"
else
  fail "the chunk summary does not read as a chunk: $(grep '^gate: ' "$work/range.out" | tail -1)"
fi
# 3. A count-only run walks every row and runs none.
{
  echo '#!/usr/bin/env bash'
  echo 'set -uo pipefail'
  echo "export GATE_LOG=$work/count.log"
  echo ". $PWD/scripts/gate-step.sh"
  echo "step sh -c 'echo row-1'"
  echo "step sh -c 'echo row-2'"
  echo 'echo "gate: $rows rows"'
} > "$work/count.sh"
GATE_COUNT_ONLY=1 bash "$work/count.sh" > "$work/count.out" 2>&1
if grep -qx 'gate: 2 rows' "$work/count.out" && ! grep -qxE 'row-[12]' "$work/count.out"; then
  ok "a count-only run counts the rows and runs none"
else
  fail "a count-only run did not count without running: $(tr '\n' '|' < "$work/count.out")"
fi
# 4. The merge adds up three chunks into one line that names them.
printf 'gate: chunk rows 1-50, all rows passed (50 rows, 1 skipped: thunk cfi)\n' > "$work/c1.log"
printf 'gate: chunk rows 51-100, all rows passed (50 rows, 1 skipped: windows guest)\n' > "$work/c2.log"
printf 'gate: chunk rows 101-141, all rows passed (41 rows, 1 skipped: shim windows census)\n' > "$work/c3.log"
merged=$(bash scripts/gate-merge.sh --expect 141 "$work/c1.log" "$work/c2.log" "$work/c3.log" 2>&1)
if [ "$merged" = "gate: all rows passed (141 rows, 3 skipped: thunk cfi, windows guest, shim windows census), run in 3 chunks: $work/c1.log rows 1-50, $work/c2.log rows 51-100, $work/c3.log rows 101-141" ]; then
  ok "three chunks merge into one line that names each log and its range"
else
  fail "the merged line is not the line the chunks add up to: $merged"
fi
# 5. A set with a gap is refused, and the refusal says how many rows were not measured.
gap=$(bash scripts/gate-merge.sh --expect 141 "$work/c1.log" "$work/c2.log" 2>&1)
if [ $? -ne 0 ] && [[ "$gap" == *"41 row(s) were not measured by any chunk"* ]]; then
  ok "a set that misses rows is refused, naming the count it misses"
else
  fail "a set that misses 41 rows was accepted: $gap"
fi
# The same merge with the total check mutated away, which the refusal above would have to catch: a merge that ignores the
# expected total reads the two chunks as a complete pass.
sed 's/if \[ -n "$expect" \] && \[ "$total" -ne "$expect" \]; then/if false; then/' scripts/gate-merge.sh > "$work/merge-mutant.sh"
if cmp -s scripts/gate-merge.sh "$work/merge-mutant.sh"; then
  fail "the total-check mutation changed nothing, so the gap check is not proved able to fail"
else
  mutant=$(bash "$work/merge-mutant.sh" --expect 141 "$work/c1.log" "$work/c2.log" 2>&1)
  # With the end check added in entry 485, a set that sums to fewer rows than it covers is refused by that check as well, so
  # the mutation no longer produces a complete pass - it produces the end check's refusal, which is the other guard doing its
  # job. Both refusals name the same defect, and the message here says which one fired.
  if [[ "$mutant" == *"all rows passed (100 rows"* ]]; then
    ok "with the total check mutated away the same two chunks read as a complete pass, so the gap check can fail"
  elif [[ "$mutant" == *"the chunks account for 100 rows and this gate has 141"* ]]; then
    ok "with the total check mutated away the same two chunks are refused by the per-chunk count check, which names the gap"
  else
    fail "the mutated merge refused the gap for a reason this row does not know: $mutant"
  fi
fi
# 6. A chunk that failed is refused, with the failed rows' names.
printf 'gate: chunk rows 101-141, 41 rows, 1 skipped, 1 failed: bash scripts/row-x.sh\n' > "$work/c3-red.log"
red=$(bash scripts/gate-merge.sh --expect 141 "$work/c1.log" "$work/c2.log" "$work/c3-red.log" 2>&1)
if [ $? -ne 0 ] && [[ "$red" == *"1 failed: bash scripts/row-x.sh"* ]]; then
  ok "a failed chunk makes the merged line a failure that names the row"
else
  fail "a failed chunk was merged as a pass: $red"
fi
# 7. A log with no chunk line is refused, because a run whose summary cannot be found measured nothing this can report.
printf 'gate: all rows passed (141 rows, 3 skipped: x)\n' > "$work/whole.log"
whole=$(bash scripts/gate-merge.sh --expect 141 "$work/whole.log" 2>&1)
if [ $? -ne 0 ] && [[ "$whole" == *"holds no chunk summary line"* ]]; then
  ok "a whole-pass log is refused as a chunk, so a chunk set cannot be padded with a run that says nothing about ranges"
else
  fail "a log with no chunk line was accepted: $whole"
fi
# 8. A single log that holds a whole pass in chunks is as good an input as the per-chunk logs, and names them by range.
cat "$work/c1.log" "$work/c2.log" "$work/c3.log" > "$work/all.log"
combined=$(bash scripts/gate-merge.sh --expect 141 "$work/all.log" 2>&1)
if [ $? -eq 0 ] && [[ "$combined" == *"run in 3 chunks: $work/all.log rows 1-50, $work/all.log rows 51-100, $work/all.log rows 101-141"* ]]; then
  ok "one log holding three chunk lines merges into the same line, naming each range"
else
  fail "a log holding three chunk lines did not merge: $combined"
fi
# 9. The same range measured twice with different results is refused: two records that disagree are not one record.
printf 'gate: chunk rows 51-100, 50 rows, 1 skipped, 1 failed: bash scripts/row-y.sh\n' > "$work/c2-other.log"
disagree=$(bash scripts/gate-merge.sh --expect 141 "$work/c1.log" "$work/c2.log" "$work/c2-other.log" "$work/c3.log" 2>&1)
if [ $? -ne 0 ] && [[ "$disagree" == *"rows 51-100 are recorded twice with different results"* ]]; then
  ok "two runs of the same range that disagree are refused by name"
else
  fail "two disagreeing records of rows 51-100 were merged: $disagree"
fi
# 10. A chunk with no skips at all - the commonest line the gate writes - is a line the merge can read. Five of the seven
# chunks a real pass produced were this shape, and the parser only ever saw the shape with skips in it.
printf 'gate: chunk rows 1-35, all rows passed (35 rows, 0 skipped)\n' > "$work/z1.log"
printf 'gate: chunk rows 36-70, all rows passed (35 rows, 0 skipped)\n' > "$work/z2.log"
zero=$(bash scripts/gate-merge.sh --expect 70 "$work/z1.log" "$work/z2.log" 2>&1)
if [ $? -eq 0 ] && [ "$zero" = "gate: all rows passed (70 rows, 0 skipped), run in 2 chunks: $work/z1.log rows 1-35, $work/z2.log rows 36-70" ]; then
  ok "two chunks with no skips merge into one line, which is the form five of seven real chunks had"
else
  fail "a chunk line with no skips was not read: $zero"
fi
# The same merge with the zero-skip arm removed, so the check above is proved able to fail: this is the defect that shipped
# in the first version of the parser, found by a reader rather than by this row (docs/DECISIONS.md entry 467).
sed 's/skipped(:\\ (.*))?)?\\)\$/skipped:\\ (.*))?\\)$/' scripts/gate-merge.sh > "$work/merge-nozero.sh"
if cmp -s scripts/gate-merge.sh "$work/merge-nozero.sh"; then
  fail "the zero-skip mutation changed nothing, so the check above is not proved able to fail"
else
  nozero=$(bash "$work/merge-nozero.sh" --expect 70 "$work/z1.log" "$work/z2.log" 2>&1)
  if [ $? -ne 0 ] && [[ "$nozero" == *"is not a form this script can add up"* ]]; then
    ok "with the zero-skip arm removed the same two chunks are refused, so the check above can fail"
  else
    fail "the mutated parser still read a chunk with no skips: $nozero"
  fi
fi
if [ "$failures" -ne 0 ]; then
  echo "gate-chunks: verdict - $failures check(s) failed"
  exit 1
fi
echo "gate-chunks: verdict - the selector runs only its range, the summary names it, and the merge adds chunks up and refuses a gap, a failure or a log it cannot read"
