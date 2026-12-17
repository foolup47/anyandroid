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
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "entry block supersessions: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# A log the tree can produce, from the rows that print the lines these entries quote: the gate's own log if it is there,
# otherwise the two rows' output gathered here.
if [ -s target/gate.log ]; then
  cp target/gate.log "$work/log.txt"
else
  bash scripts/row-shim-table-agreement.sh > "$work/log.txt" 2>&1 || true
fi
log="$work/log.txt"

run() {  # run <supersessions file> <log> <entry...>
  local file=$1 lg=$2; shift 2
  local args=()
  for e in "$@"; do args+=(--entry "$e"); done
  python3 scripts/entry-blocks.py docs/DECISIONS.md "$lg" --kind log --supersessions "$file" "${args[@]}" 2>&1
}

# 1. The real file.
if out=$(run scripts/entry-block-supersessions.txt "$log" 147); then
  grep -q "blocks with a line missing from the log: 0" <<<"$out" \
    && echo "entry block supersessions: entry 147's superseded line is excused and the rest of its block is in the log" \
    || fail "entry 147 still reports a missing line with the real supersession file: $out"
else
  fail "the real supersession file does not pass: $out"
fi

old_line="  | imports: 348, the shim provides 278, this row binds 66 to a trap each, 4 weak left at zero"
new_line="  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 4 weak left at zero"

# 2. A successor that does not quote the correction.
sed 's/\t497\t/\t404\t/' scripts/entry-block-supersessions.txt > "$work/wrong-successor.txt"
out=$(run "$work/wrong-successor.txt" "$log" 147) || true
grep -q "does not quote the correction" <<<"$out" \
  && echo "entry block supersessions: a successor that does not quote the correction is refused" \
  || fail "a supersession naming a successor that does not quote the correction was accepted: $out"

# 3. A supersession for a line the log does print.
printf '147\t497\t%s\t%s\n' "  | imports: 348, the shim provides 326, this row binds 18 to a trap each, 4 weak left at zero" "$new_line" > "$work/present.txt"
out=$(run "$work/present.txt" "$log" 147) || true
grep -q "the supersession is unnecessary" <<<"$out" \
  && echo "entry block supersessions: a supersession for a line the log prints is refused as unnecessary" \
  || fail "a supersession for a line the log prints was accepted: $out"

# 4. A correction that is not in the log.
printf '147\t497\t%s\t%s\n' "$old_line" "  | imports: 348, the shim provides 999, this row binds 0 to a trap each, 4 weak left at zero" > "$work/notinlog.txt"
out=$(run "$work/notinlog.txt" "$log" 147) || true
grep -q "is not in the log" <<<"$out" \
  && echo "entry block supersessions: a correction the log does not print is refused" \
  || fail "a supersession whose correction is not in the log was accepted: $out"

# 5. A supersession excuses one line, not the block: take another line of the same block out of the log.
grep -v "^  | imports: 348, the shim provides 326" "$log" | grep -v "^  | .*imports: 348" > "$work/thin.txt" || true
out=$(run scripts/entry-block-supersessions.txt "$work/thin.txt" 147) || true
if grep -q "block at line" <<<"$out"; then
  echo "entry block supersessions: with a second line of the block missing from the log, the row still fails"
else
  fail "a supersession excused the whole block: $out"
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
out=$(run scripts/entry-block-supersessions.txt "$log" 147) || true
if grep -q "0 refused" <<<"$out"; then
  echo "entry block supersessions: with the supersession on file the same exception above the ceiling is allowed"
else
  fail "the exception above the ceiling was refused even with its supersession: $out"
fi

if [ "$failures" -ne 0 ]; then
  echo "entry block supersessions: verdict - $failures check(s) failed"
  exit 1
fi
echo "entry block supersessions: a superseded line is excused only when a newer entry quotes the correction and the log prints it, and nothing else in the block is excused"
