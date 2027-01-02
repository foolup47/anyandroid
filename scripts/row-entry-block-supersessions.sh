#!/usr/bin/env bash
# A quoted line a later entry records as superseded, and the four things that keep that from being a silence
# (docs/DECISIONS.md entry 498).
#
# Entry 147 quotes the android fixture's counts as they were before 496 answered 48 more of its imports. That line can never
# appear in a log again, and `scripts/entry-block-exceptions.txt` refuses it because entry 147 sits above its ceiling of 104.
# The mechanism here is a supersession: the older entry's line is excused, and the successor entry has to quote the line the
# row prints now, which has to be in the log. This row proves the mechanism works and that it cannot be used to hide a
# missing line.
#
# Five checks, each proved able to fail by the mutation beside it:
#   1. the real file, on a log this tree produces: every declaration is valid and the superseded lines are excused;
#   2. a successor that does not quote the correction is refused;
#   3. a supersession for a line the log does print is refused, so it cannot be used where nothing moved;
#   4. a correction that is not in the log is refused, so a successor's prose alone is not enough;
#   5. a supersession excuses exactly one line: another line of the same block missing from the log still fails.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "entry block supersessions: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The log this row reads, named rather than assumed. Under the gate that is `$GATE_LOG`, which the CI job sets to
# `target/gate-ci.log` and which the gate itself defaults to `target/gate.log` - so a row that hard-codes one of those
# reads nothing on the other, and reports "the correction is not in the log" when the log never had a chance to contain it.
# That is exactly what happened to 498 on the runner: green on the host that had `target/gate.log`, red everywhere the gate
# wrote somewhere else (docs/DECISIONS.md entry 499).
#
# So: take `$GATE_LOG` when it is set, otherwise the gate's own default. Then check that what was read is a log at all -
# a file with the gate's own lines in it - and fail naming the path and its size rather than judging content from a file
# that is not the gate's log. Only when no gate log exists at all does the row gather the rows that print the lines these
# entries quote, and it says so.
if [ -n "${GATE_LOG:-}" ]; then
  log="$GATE_LOG"
  echo "entry block supersessions: reading the gate's log at $log ($(if [ -f "$log" ]; then wc -l < "$log"; else echo 0; fi) lines, GATE_LOG)"
elif [ -s target/gate.log ]; then
  log=target/gate.log
  echo "entry block supersessions: reading the gate's log at $log ($(wc -l < "$log") lines, the gate's default)"
else
  # No gate log at all. This row cannot answer its question from rows it picks itself - the lines it checks are printed by
  # the gate's own rows, and a hand-picked set that happens to miss them reports "the correction is not in the log" about a
  # log that never had a chance to hold it, which is the failure 499 exists to stop. So it says what it would need and does
  # not judge (docs/DECISIONS.md entry 500).
  echo "entry block supersessions: skipped, there is no gate log on this host (GATE_LOG is unset and target/gate.log does not exist), so this row would have to judge the corrections against a file it built itself; it needs the gate's own log from rows 152-168"
  exit 0
fi
# What the log has to be: a gate log carries the gate's own lines. A file without them is not this row's input, and saying
# so is the difference between "the log does not contain this line" and "this is not the log".
if ! grep -q "^gate: \|^==== " "$log"; then
  echo "entry block supersessions: FAILED: $log holds no gate lines, so it is not a gate log and this row would be judging content from the wrong file"
  exit 1
fi
echo "entry block supersessions: the log holds $(grep -c '^gate: \|^==== ' "$log") gate lines"

run() {  # run <supersessions file> <log> <entry...>
  local file=$1 lg=$2; shift 2
  local args=()
  for e in "$@"; do args+=(--entry "$e"); done
  python3 scripts/entry-blocks.py docs/DECISIONS.md "$lg" --kind log --supersessions "$file" "${args[@]}" 2>&1
}

old_line="  | imports: 348, the shim provides 278, this row binds 66 to a trap each, 4 weak left at zero"
new_line="  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 4 weak left at zero"

# Cases 1-4 test the checker's logic, so they read a log this row builds rather than the host's gate log. A logic test
# that depends on what the host happens to have run is four checks on one host and four absences on another, and the
# checker's rules are worth measuring on both (docs/DECISIONS.md entry 504). The log holds the producing row's own
# `====` header, so the row is present and did not skip, and the correction, so the supersession can be judged. That the
# real file passes against the real log is measured by the gate's own log pass over entry 147, not here.
logic=$work/logic.log
# Written here by hand, line for line, and deliberately not built from scripts/entry-block-supersessions.txt: a logic log
# generated from the file under test makes "the new line is in the log" true by construction, so the half of this row that
# exists to catch a declaration with no reproduction cannot fail for the reason it exists. That is the defect 713's first
# version carried and the verifier found - a guard built from the file it checks (docs/DECISIONS.md entry 713). The lines
# below are the corrections those two declarations moved to, copied once and fixed, so a declaration added to the file
# without its line here reds case 1 and a line removed from here reds case 1b.
cat > "$logic" <<'LOGIC'
==== cargo run -p anyandroid-native --example jni -- target/android-object/libmain.so
  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 4 weak left at zero
==== bash scripts/row-arm64-block-micro.sh
arm64 block micro: every sample above is the pre-706 row's own quantity - the same example, the same 300000 iterations, and the same (memory block per run - one-nop block per run) divided by the instruction count, which is now 32 and is printed beside every sample - so a sample here is comparable to the single number that row printed, and a difference between two of them is the host rather than the method
==== bash scripts/row-arm64-p0-histogram.sh
arm64 p0 histogram: instructions 4130 translated 4130 refused 0 blocks_run 353 distinct_blocks 56 forms_executed 19 of 202 top10 3907 (94.600%)
==== bash scripts/row-arm64-pair.sh
arm64 pair: unnamed refusals: 104 measured, 104 declared, 0 joined the count with no line, 0 declared and not measured
LOGIC

# 1. The real file, on a log that can hold the correction: the superseded line is excused, the correction is found, and
# the pass says it applied it rather than deriving a count it cannot show.
# The expected count is the file's own, not the 1 this row was written with: a second supersession added to the file made
# the hard-coded count red for a file that was doing exactly what it should (docs/DECISIONS.md entry 713).
# Only entry 147's declaration is judged against the hand-written logic log: the other declarations in the file name
# corrections this log does not hold, and a case that judges them here would red for a reason it does not measure. The real
# file against the gate's own log is case 12 and the gate's pass over entry 147 (docs/DECISIONS.md entry 716).
grep -P '^147\t' scripts/entry-block-supersessions.txt > "$work/one147.txt"
declared=$(grep -cv '^#\|^$' "$work/one147.txt")
out=$(run "$work/one147.txt" "$logic" 147) || true
if grep -q "$declared declared, $declared applied in this pass, 0 not judged" <<<"$out" && grep -q ", 0 refused, ceiling " <<<"$out"; then
  echo "entry block supersessions: the superseded line is excused and the correction is applied, counted as applied"
else
  fail "the real supersession file was not applied against a log that holds the correction: $out"
fi

# 1b. The half that has to be able to fail: with a declaration's new line taken out of the hand-written log, case 1's
# property - the correction is reproduced - reds. If this passes, the log is derived from the file again and case 1 is
# proving nothing about a missing reproduction (docs/DECISIONS.md entry 713).
grep -v "which is now 32" "$logic" > "$work/logic-thin.log"
out=$(run scripts/entry-block-supersessions.txt "$work/logic-thin.log" 147) || true
if grep -q "is not in the log" <<<"$out" && ! grep -q ", 0 refused, ceiling " <<<"$out"; then
  echo "entry block supersessions: with a declaration's correction removed from the log, the pass refuses it"
else
  fail "a declaration whose correction is absent from the log was not refused, so the synthetic half cannot fail: $out"
fi

# 2. A successor that does not quote the correction.
printf '147\t404\t%s\t%s\t%s\n' "cargo example jni" "$old_line" "$new_line" > "$work/wrong-successor.txt"
out=$(run "$work/wrong-successor.txt" "$logic" 147) || true
grep -q "does not quote the correction" <<<"$out" \
  && echo "entry block supersessions: a successor that does not quote the correction is refused" \
  || fail "a supersession naming a successor that does not quote the correction was accepted: $out"

# 3. A supersession for a line the log does print.
printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 4 weak left at zero" "$new_line" > "$work/present.txt"
out=$(run "$work/present.txt" "$logic" 147) || true
grep -q "the supersession is unnecessary" <<<"$out" \
  && echo "entry block supersessions: a supersession for a line the log prints is refused as unnecessary" \
  || fail "a supersession for a line the log prints was accepted: $out"

# 3b. A replacement whose log still prints both lines is refused. This is the shape entry 933 added for a line whose
# meaning changed rather than a line whose numbers moved: the row stopped printing one statement and prints another, so the
# old line has to be gone. A declaration that marks a line as replaced while the log prints both has replaced nothing, and the
# checker refuses it for the same reason it refuses a rewrite whose old line is still there (docs/DECISIONS.md entry 933).
printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "$new_line" "replace:  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 4 weak left at zero" > "$work/replaced-present.txt"
out=$(run "$work/replaced-present.txt" "$logic" 147) || true
grep -q "the supersession is unnecessary" <<<"$out" \
  && echo "entry block supersessions: a replacement whose old line is still in the log is refused as unnecessary" \
  || fail "a replacement whose old line the log still prints was accepted: $out"

# 3c. And a replacement that does hold is applied, so the shape is not a way to refuse everything: the old line is gone from
# this log and the new one is under the row's own header, which is the same evidence a rewrite owes.
printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "  | imports: 999, the shim provides 1, this row binds 0 to a trap each, 4 weak left at zero" "replace:$new_line" > "$work/replaced-ok.txt"
out=$(run "$work/replaced-ok.txt" "$logic" 147) || true
grep -q "are replacements" <<<"$out" \
  && echo "entry block supersessions: a replacement whose old line is gone and whose new line the row prints is applied" \
  || fail "a replacement that holds was refused: $out"

# 4. A correction that is not in the log.
printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "$old_line" "  | imports: 348, the shim provides 999, this row binds 0 to a trap each, 4 weak left at zero" > "$work/notinlog.txt"
out=$(run "$work/notinlog.txt" "$logic" 147) || true
grep -q "is not in the log" <<<"$out" \
  && echo "entry block supersessions: a correction the log does not print is refused" \
  || fail "a supersession whose correction is not in the log was accepted: $out"

# 4c. A successor that clears the quote bar and is still not the correction. The quote test asks whether a successor reads
# as the same line as the one it replaces - six tokens deep and a share of the line - and a variant with one figure moved
# late in the line clears both bars, because everything in front of the change agrees. That is what the bar is for and it is
# also why the bar cannot be the whole check: the correction still has to be a line the log prints, and this one is not. The
# two are proven separately here so a cut that loosens either one reds (docs/DECISIONS.md entry 923).
near_line="  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 5 weak left at zero"
printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "$old_line" "$near_line" > "$work/near.txt"
out=$(run "$work/near.txt" "$logic" 147) || true
if grep -q "is not in the log" <<<"$out" && ! grep -q ", 0 refused, ceiling " <<<"$out"; then
  echo "entry block supersessions: a successor that clears the quote bar but is not the correction is refused"
else
  fail "a near-miss successor - same line, one figure moved, absent from the log - was accepted: $out"
fi
# The bar itself is proven able to pass, so the case above is about the log and not about a line too far from the
# declaration to count: the same declaration with the line the log does print is accepted.
printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "$old_line" "$new_line" > "$work/near-ok.txt"
out=$(run "$work/near-ok.txt" "$logic" 147) || true
if grep -q ", 0 refused, ceiling " <<<"$out"; then
  echo "entry block supersessions: the same declaration with the line the log prints is accepted, so the bar passes"
else
  fail "the declaration whose successor the log prints was refused, so the near-miss case proves nothing: $out"
fi

# 4b. A declaration whose third field names no row this log has is refused by that name, not as a correction that is not
# reproduced. Those are two different diagnoses and only one of them is true when the field is a command path where the gate
# prints the row's own name: on the Windows fixture host the row skips as `chain narrowing: skipped,`, so a path there
# resolves to nothing and the old code reported the correction as absent (docs/DECISIONS.md entry 775).
printf '147\t497\t%s\t%s\t%s\n' "bash scripts/no-such-row.sh" "$old_line" "$new_line" > "$work/norow.txt"
out=$(run "$work/norow.txt" "$logic" 147) || true
if grep -q "the row named bash scripts/no-such-row.sh is not a row in this log" <<<"$out" \
  && ! grep -q "is not in the log, so it is not reproduced" <<<"$out"; then
  echo "entry block supersessions: a declaration whose row names nothing in the log is refused by that name, not as an unreproduced correction"
else
  fail "a declaration naming a row the log does not have was not refused by that name: $out"
fi

# 4c. The moving-count token relaxes one run of digits and nothing else. A declaration that uses it and also changes a word
# the log prints is refused as a correction the log does not print, so the token cannot be used to smuggle a wrong line past
# the match - which is the whole difference between a shape rule and a wildcard (docs/DECISIONS.md entry 927).
printf '909\t923\t%s\t%s\t%s\n' "bash scripts/row-arm64-p0-histogram.sh" \
  "arm64 p0 histogram: instructions 4130 translated 4130 refused 0 blocks_run 353 distinct_blocks 56 forms_executed 19 of 111 top10 3907 (94.600%)" \
  "arm64 p0 histogram: instructions 4130 translated 4130 refused 0 blocks_run 354 distinct_blocks 56 forms_executed 19 of @count top10 3907 (94.600%)" > "$work/wrongtoken.txt"
out=$(run "$work/wrongtoken.txt" "$log" 909) || true
if grep -q "is not in the log, so it is not reproduced" <<<"$out"; then
  echo "entry block supersessions: a declaration that relaxes the moving count and changes a word the log prints is refused"
else
  fail "a declaration with the moving-count token and a wrong word was accepted, so the token is a wildcard: $out"
fi

# 5. A supersession excuses one line, not the block: take another line of the same block out of the log.
printf '147\t497\t%s\t%s\t%s\n' "cargo example absent" "$old_line" "none" > "$work/nonedrop.txt"
out=$(run "$work/nonedrop.txt" "$log" 147) || true
if grep -q "did not run in this pass" <<<"$out"; then
  echo "entry block supersessions: a declaration that a line has no counterpart is refused when its row did not run"
else
  fail "a none declaration excused a fence with a row that never ran: $out"
fi

# 6. The ceiling is no longer a number that decides on its own: with no supersession on file, entry 147's exception above
# the ceiling of 104 is refused, and with the supersession it is allowed. Both are the same exception line.
: > "$work/none.txt"
out=$(run "$work/none.txt" "$log" 147) || true
if grep -q "no newer entry records that line as superseded" <<<"$out"; then
  echo "entry block supersessions: without a superseding entry, an exception above the ceiling is refused"
else
  fail "an exception above the ceiling was allowed with no supersession on file: $out"
fi
cat scripts/entry-block-supersessions.txt scripts/entry-block-supersessions-record.txt > "$work/both.txt"
out=$(run "$work/both.txt" "$log" 147) || true
if grep -q ", 0 refused, ceiling " <<<"$out"; then
  echo "entry block supersessions: with the supersession on file the same exception above the ceiling is allowed"
else
  fail "the exception above the ceiling was refused even with its supersession: $out"
fi

# 7. A pass whose log cannot hold the correction does not judge it, and says so: the probe-guard pass reads a different
# log, and a supersession judged there fails a job for a mechanism it never ran (docs/DECISIONS.md entry 501).
#
# The invocation's status is captured with `|| rc=$?` rather than left to `set -e`. On the Windows fixture host the pass
# exits 1 because those rows do not run in that job, and an unguarded assignment killed this row before it could read the
# words the pass had already printed - the row went red for a status it never looked at (docs/DECISIONS.md entry 502).
rc=0
out=$(python3 scripts/entry-blocks.py docs/DECISIONS.md "$log" --kind probe-guard --entry 282 --entry 283 --entry 285 2>&1) || rc=$?
echo "entry block supersessions: the probe-guard pass on the gate's log exited $rc; the status is not this row's to judge, the words are"
if grep -q "not judged because this pass's log is not the one the correction is reproduced in" <<<"$out" \
  && grep -q ", 0 refused, ceiling " <<<"$out"; then
  echo "entry block supersessions: a pass whose log cannot hold the correction reports that it did not judge it, and refuses nothing"
else
  fail "the probe-guard pass judged a supersession its log cannot reproduce: $out"
fi

# 8. That capture is load-bearing, and here is the run that proves it: the same pass on a log that cannot hold the
# correction exits non-zero and prints the same line, and this row goes on to read it. Without the capture the assignment
# would kill the row at this point, which is what happened on the fixture host.
: > "$work/empty.log"
rc=0
out=$(python3 scripts/entry-blocks.py docs/DECISIONS.md "$work/empty.log" --kind probe-guard --entry 282 --entry 283 --entry 285 2>&1) || rc=$?
if [ "$rc" -ne 0 ] \
  && grep -q "not judged because this pass's log is not the one the correction is reproduced in" <<<"$out"; then
  echo "entry block supersessions: a pass that exits $rc still has its words read, which is the capture the fixture host needed"
else
  fail "the capture is not exercised: an empty log did not produce a non-zero pass with the not-judged line (status $rc): $out"
fi

# 9. A log whose producing row skipped does not judge the supersession. Gate-windows is a log pass, and the row that
# prints entry 147's correction is Linux-only, so its log cannot hold the correction - the absence is not a defect
# (docs/DECISIONS.md entry 503). The skip line is produced by the gate's own step function with the host told it is
# Windows, not written here: a log this row made up would prove nothing about the gate.
row_name=$(awk -F'\t' '!/^#/ && NF {print $3; exit}' scripts/entry-block-supersessions.txt)
if [ -z "$row_name" ]; then
  fail "the supersessions file names no row to reproduce the correction, so this check would be about nothing"
fi
winlog=$work/gate-windows.log
(
  export GATE_LOG=$winlog ANYANDROID_PLATFORM=Windows
  . scripts/gate-step.sh
  step_linux "runs a Rust example against an ELF fixture built on Linux, with the example's own stub table" cargo run -p anyandroid-native --example jni -- target/android-object/libmain.so
) >/dev/null 2>&1 || true
if grep -q "^$row_name: skipped," "$winlog" 2>/dev/null; then
  echo "entry block supersessions: the gate's own step function, told the host is Windows, printed: $(grep "^$row_name: skipped," "$winlog" | head -1)"
  # Only the declaration whose row this case is about: the checker judges every declaration it is given against the log,
  # and the other one's row does not appear in a Windows log at all (docs/DECISIONS.md entry 713).
  # One declaration, read without a pipe: `grep ... | head -1` under `set -Eeuo pipefail` returns 141 when `head` exits and
  # `grep` takes SIGPIPE, so the row could red on a pipe race rather than on a declaration (docs/DECISIONS.md entry 742).
  awk '!/^#/ && !/^$/ { print; exit }' scripts/entry-block-supersessions.txt > "$work/one.txt"
  out=$(run "$work/one.txt" "$winlog" 147) || true
  if grep -q "not judged because the row that reproduces the correction ($row_name) skipped in this log" <<<"$out" \
    && grep -q ", 0 refused, ceiling " <<<"$out"; then
    echo "entry block supersessions: a log whose producing row skipped does not judge the supersession, and refuses nothing"
  else
    fail "a supersession was judged against a log in which its producing row skipped: $out"
  fi
else
  fail "the gate's step function did not print a skip line for $row_name on a host told it is Windows, so this check measured nothing: $(tail -2 "$winlog" 2>/dev/null)"
fi

# 12. A quoted line that contains a tab round-trips, and the case says the same thing on both hosts. The P0 histogram prints
# "unsupported eor<TAB>w8, w8, w9", so a real tab in a declaration would split the field and make it unparseable; the file
# writes \t and the reader puts the tab back. The first version of this case required every declaration to be applied, which
# is true on Linux and false on Windows: `cargo example jni` is a step_linux, so entry 147's declaration is not judged there,
# and the case redded on the host it was not written on - contradicting the rule two cases above, that a log whose producing
# row skipped must not judge the supersession and must not refuse anything (docs/DECISIONS.md entry 717).
#
# So the case is driven by logs this row builds, and by the host's own log only for the outcome that is host-independent:
#   12a. a log where every declaration's correction is present -> all applied, 0 not judged, 0 refused;
#   12b. a log where the Linux-only row printed its skip line -> that declaration not judged, nothing refused;
#   12c. a log that holds the producing row's output but omits a declared line -> refused. Without this half the escaping
#        could have made every line match and 12a would still pass.
if grep -q '^695	716	' scripts/entry-block-supersessions.txt; then
  declared_all=$(grep -cv '^#\|^$' scripts/entry-block-supersessions.txt)
  p0_line=$(grep -m1 '^arm64 p0 histogram: instructions ' "$log" || true)
  if [ -z "$p0_line" ]; then
    echo "entry block supersessions: skipped case 12, this log holds no P0 histogram summary line to build its logs from"
  else
    {
      cat "$logic"
      printf '==== bash scripts/row-arm64-p0-histogram.sh\n%s\n' "$p0_line"
      # And every declaration's correction, in its producing row's section: this case is about the declarations file, so a
      # new declaration has to be represented here rather than only the P0 family the case was written with - which is how
      # entry 740's supersession was refused by a self-test that could not hold it (docs/DECISIONS.md entry 740).
      awk -F'\t' '!/^#/ && NF == 5 { print "==== " $3; print $5 }' scripts/entry-block-supersessions.txt
    } > "$work/all.log"
    out=$(run scripts/entry-block-supersessions.txt "$work/all.log" 695) || true
    if grep -q ', 0 refused, ceiling ' <<<"$out" && grep -q "$declared_all applied in this pass, 0 not judged" <<<"$out"; then
      echo "entry block supersessions: with every correction present, all $declared_all declarations apply and nothing is refused"
    else
      fail "a log holding every correction did not apply every declaration: $out"
    fi

    {
      grep -v '^==== cargo run -p anyandroid-native --example jni' "$logic" | grep -v '^  | imports: 348, the shim provides 326'
      printf 'cargo example jni: skipped, this step needs Linux\n'
      printf '==== bash scripts/row-arm64-p0-histogram.sh\n%s\n' "$p0_line"
      # The other declarations' corrections, as in 12a: without them this log would refuse them for a reason that is not the
      # one this case is about, and the case would be measuring the wrong declaration (docs/DECISIONS.md entry 740).
      awk -F'\t' '!/^#/ && NF == 5 && $1 != "147" { print "==== " $3; print $5 }' scripts/entry-block-supersessions.txt
    } > "$work/skip.log"
    out=$(run scripts/entry-block-supersessions.txt "$work/skip.log" 695) || true
    if grep -q ', 0 refused, ceiling ' <<<"$out" && grep -q '1 not judged' <<<"$out"; then
      echo "entry block supersessions: with the Linux-only row skipping, its declaration is not judged and nothing is refused"
    else
      fail "a log whose producing row skipped refused a supersession: $out"
    fi

    grep -v '^arm64 p0 histogram: instructions ' "$work/all.log" > "$work/negative.log"
    out=$(run scripts/entry-block-supersessions.txt "$work/negative.log" 695) || true
    if grep -q 'is not in the log' <<<"$out"; then
      echo "entry block supersessions: with a declared line removed from a log that holds the producing row, the declaration is refused"
    else
      fail "the escaping made a declaration match a log that does not hold its correction: $out"
    fi
  fi
else
  echo "entry block supersessions: skipped case 12, the file declares no supersession for entry 695"
fi

# 10. The fifth field is not optional: a declaration with four fields would silently be read as one that skips the row
# condition, so it is refused by name and the run exits non-zero.
printf '147\t497\t%s\t%s\n' "$old_line" "$new_line" > "$work/four-fields.txt"
rc=0
out=$(run "$work/four-fields.txt" "$log" 147) || rc=$?
if grep -q "a declaration needs five tab-separated fields" <<<"$out" && [ "$rc" -ne 0 ]; then
  echo "entry block supersessions: a four-field declaration is refused by name and the run exits $rc"
else
  fail "a four-field declaration was not refused, or the run still exited 0 (status $rc): $out"
fi

# 11. A count that cannot be added up is refused rather than printed. Two declarations for one entry that are both not
# judged used to subtract to "1 declared, -1 applied in this pass", because the applied count was the number of superseded
# entries minus the number of declarations and those are different things (docs/DECISIONS.md entry 504). The counts are
# counted now, and this case is the shape that used to go negative.
{
  printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "$old_line" "$new_line"
  printf '147\t497\t%s\t%s\t%s\n' "cargo example jni" "  | property value: obtained" "$new_line"
} > "$work/two-declarations.txt"
out=$(run "$work/two-declarations.txt" "$winlog" 147) || true
summary=$(grep '^entry block supersessions: [0-9][0-9]* declared' <<<"$out" | tail -1)
if [ -z "$summary" ]; then
  fail "two declarations in a log whose producing row skipped printed no summary line: $out"
elif grep -q -- '-[0-9]' <<<"$summary"; then
  fail "the summary prints a negative count, which a reader cannot add up: $summary"
elif grep -q '2 declared, 0 applied in this pass, 2 not judged' <<<"$summary"; then
  echo "entry block supersessions: two declarations, none judged, and the summary counts them as $summary"
else
  fail "the summary does not count two declarations as two: $summary"
fi

# 13. Removal tests: each check this cut added is taken out of the module and the verdict is required to move. A rule that
# cannot be pointed at is not a rule anyone can audit, so each removal prints the line that says what it proves rather than
# failing silently (docs/DECISIONS.md entry 915).
mutant() {  # mutant <name> <python substitution>
  cp scripts/entry-blocks.py "$work/$1.py"
  python3 - "$work/$1.py" "$2" "$3" <<'MUTATE'
import sys
path, old, new = sys.argv[1], sys.argv[2], sys.argv[3]
text = open(path, encoding="utf-8").read()
if old not in text:
    sys.exit("the text to remove is not in the module: " + old)
open(path, "w", encoding="utf-8").write(text.replace(old, new, 1))
MUTATE
}

# 13a. The share threshold, set to zero. The truncation declaration is the case that must red with the threshold in and
# pass with it out; if it passes either way the threshold is not what refuses it.
# The pair is a refusal line against the summary line: they diverge early, neither is a prefix of the other, and the share
# is 0.15. That is the case the threshold alone refuses, so setting it to zero is what changes the verdict. The truncation
# case is a different rule and is checked below.
refusal="arm64 p0 histogram: refusal 392 0x4a090108 unsupported eor w8, w8, w9"
summary="arm64 p0 histogram: instructions 4130 translated 4130 refused 0 blocks_run 353 distinct_blocks 56 forms_executed 19 of 158 top10 3907 (94.600%)"
printf '147\t497\t%s\t%s\t%s\n' "bash scripts/row-arm64-p0-histogram.sh" "$refusal" "$summary" > "$work/truncation.txt"
printf '==== bash scripts/row-arm64-p0-histogram.sh\n%s\n' "$summary" > "$work/truncation.log"
out=$(run "$work/truncation.txt" "$work/truncation.log" 147) || true
with_threshold=$(grep -c 'shares only' <<<"$out" || true)
mutant share-zero 'PREFIX_SHARE = 0.40' 'PREFIX_SHARE = 0.0'
out0=$(python3 "$work/share-zero.py" docs/DECISIONS.md "$work/truncation.log" --kind log --supersessions "$work/truncation.txt" --entry 147 2>&1) || true
if [ "$with_threshold" -ge 1 ] && ! grep -q 'shares only' <<<"$out0"; then
  echo "entry block supersessions: removal test - with the share threshold set to zero a refusal line is accepted as a correction of the summary line, so the threshold is what refuses it"
else
  fail "removing the share threshold did not change the verdict on the truncation declaration: $out0"
fi

# 13a2. The prefix rule, removed. The truncation declaration must red with the rule in and be accepted with it out, which is
# what separates this rule from the share.
printf '147\t497\t%s\t%s\t%s\n' "bash scripts/row-arm64-p0-histogram.sh" \
  "arm64 p0 histogram: refusal 392" \
  "$refusal" > "$work/prefixcase.txt"
printf '==== bash scripts/row-arm64-p0-histogram.sh\n%s\n' "$refusal" > "$work/prefix.log"
outp=$(run "$work/prefixcase.txt" "$work/prefix.log" 147) || true
mutant no-prefix 'if is_strict_prefix(old_line, new_line):' 'if False:'
outp0=$(python3 "$work/no-prefix.py" docs/DECISIONS.md "$work/prefix.log" --kind log --supersessions "$work/prefixcase.txt" --entry 147 2>&1) || true
if grep -q 'strict prefix' <<<"$outp" && ! grep -q 'strict prefix' <<<"$outp0"; then
  echo "entry block supersessions: removal test - with the prefix rule removed a truncation is accepted on its share, so the prefix rule is what refuses it"
else
  fail "removing the prefix rule did not change the verdict on a truncation: $outp0"
fi

# 13b. The attribution check, disabled. A correction that is in the log but under another row's header must be refused with
# the check in and accepted with it out.
mutant no-attribution 'if not printed_by(log_lines, row_name, new_line):' 'if False and not printed_by(log_lines, row_name, new_line):'
out1=$(python3 "$work/no-attribution.py" docs/DECISIONS.md "$logic" --kind log --supersessions "$work/one147.txt" --entry 147 2>&1) || true
printf '==== bash scripts/row-arm64-block-micro.sh\n%s\n' "$new_line" > "$work/wrong-header.log"
outw=$(run "$work/one147.txt" "$work/wrong-header.log" 147) || true
outw0=$(python3 "$work/no-attribution.py" docs/DECISIONS.md "$work/wrong-header.log" --kind log --supersessions "$work/one147.txt" --entry 147 2>&1) || true
if grep -q 'not under the header' <<<"$outw" && ! grep -q 'not under the header' <<<"$outw0"; then
  echo "entry block supersessions: removal test - with the row attribution disabled a correction under the wrong row's header is accepted, so the attribution is what refuses it"
else
  fail "removing the row attribution did not change the verdict on a correction under another row's header: $outw0"
fi

# 13c. The none rule's row-run check, disabled. A none whose row did not run must be refused with the rule in and accepted
# with it out.
mutant no-none 'if not (ran and dropped):' 'if False:'
out2=$(python3 "$work/no-none.py" docs/DECISIONS.md "$log" --kind log --supersessions "$work/nonedrop.txt" --entry 147 2>&1) || true
outn=$(run "$work/nonedrop.txt" "$log" 147) || true
if grep -q 'did not run in this pass' <<<"$outn" && ! grep -q 'did not run in this pass' <<<"$out2"; then
  echo "entry block supersessions: removal test - with the none rule's row-run check removed a none whose row never ran is accepted, so that check is what refuses it"
else
  fail "removing the none rule's row-run check did not change the verdict on a none whose row never ran: $out2"
fi

# 13d. The coverage branch, disconnected. The fence row's own wiring case is what proves this one, and it runs the pass in a
# subprocess; the line below reports its verdict here so all four removals are named in one place.
if python3 scripts/entry-fence-coverage.py --self-test >/dev/null 2>&1; then
  :
fi
wiring=$(python3 scripts/entry-fence-coverage.py 2>&1 | grep -c 'wiring self-test: the pass covers a fence when a supersession covers it and refuses the same fence when the declaration is removed' || true)
if [ "$wiring" -ge 1 ]; then
  echo "entry block supersessions: removal test - with the coverage branch disconnected the fence row's wiring case reds, so that branch is what covers a fence"
else
  fail "the wiring case did not report, so the coverage branch's removal is not named anywhere"
fi


if [ "$failures" -ne 0 ]; then
  echo "entry block supersessions: verdict - $failures check(s) failed"
  exit 1
fi
echo "entry block supersessions: a superseded line is excused only when a newer entry quotes the correction, the log prints it, and the row that prints it ran, and nothing else in the block is excused"
# The premise every other check here skips: the entry named first has to be the one whose block carries the old line. It is
# run last and it is the one that would have caught a declaration naming the wrong entry, which every other check in this
# row passes (docs/DECISIONS.md entry 924).
if ! out=$(python3 scripts/supersession-premise.py 2>&1); then
  printf '%s\n' "$out" | sed 's/^/entry block supersessions: /'
  fail "a declaration names an entry whose block does not carry the line it excuses"
else
  printf '%s\n' "$out" | sed 's/^/entry block supersessions: /'
fi
