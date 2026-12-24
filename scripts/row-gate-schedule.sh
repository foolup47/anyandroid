#!/bin/bash
# Does the gate's schedule come from measured times, and does it say when it cannot?
#
# The schedule was a constant list of chunks and it cost three runs in a row - a chunk that stopped fitting, an overlap, a
# truncation (docs/DECISIONS.md entry 775). This row proves the four properties the derived schedule has to have: every chunk
# predicted under the budget, a row over the budget alone in its own chunk, the chunk list covering the range exactly once, and
# an unmeasured row reported as unmeasured rather than assumed fast.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "gate schedule: FAILED: $1" >&2; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
store=$work/times.txt

# A known table: ten rows, one of them far over the budget, and a budget of ten seconds.
{
  echo '# synthetic'
  for row in 1 2 3 4 5 6 7 8 9 10; do
    case $row in
      1|2|3) echo "$row 3" ;;
      4) echo "$row 40" ;;
      *) echo "$row 2" ;;
    esac
  done
} > "$store"

plan=$(python3 scripts/gate-schedule.py --store "$store" --from 1 --to 10 --budget 10 2>/dev/null)
echo "gate schedule: the plan for ten rows with one at forty seconds and a ten second budget: $(printf '%s' "$plan" | tr '\n' ' ')"

# 1. The over-budget row is alone.
if ! grep -qx '4:4' <<<"$plan"; then
  fail "the row over the budget is not alone in its own chunk: $(printf '%s' "$plan" | tr '\n' ' ')"
fi
# 2. Every other chunk stays under the budget, and 4:4 is the only single over-budget chunk.
python3 - "$store" "$plan" <<'PY' || exit 1
import sys
sys.path.insert(0, 'scripts')
import importlib.util
spec = importlib.util.spec_from_file_location('sched', 'scripts/gate-schedule.py')
sched = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sched)
times = sched.read_store(sys.argv[1])
plan = [tuple(int(x) for x in line.split(':')) for line in sys.argv[2].split()]
budget = 10.0
bad = []
for (a, b) in plan:
    predicted = sum(times.get(row, 3.0) for row in range(a, b + 1))
    if predicted > budget and not (a == b and times.get(a, 3.0) > budget):
        bad.append((a, b, predicted))
if bad:
    print('gate schedule: FAILED: chunk(s) over the budget without being a single over-budget row: %r' % (bad,))
    sys.exit(1)
print('gate schedule: every chunk is predicted under the budget, and the only one over it is a single row')
PY
# 3. The plan covers the range exactly once, in order.
python3 - "$plan" <<'PY' || exit 1
import sys
plan = [tuple(int(x) for x in line.split(':')) for line in sys.argv[1].split()]
rows = []
for (a, b) in plan:
    rows.extend(range(a, b + 1))
if rows != list(range(1, 11)):
    print('gate schedule: FAILED: the plan does not cover 1-10 exactly once in order: %r' % (rows,))
    sys.exit(1)
print('gate schedule: the plan covers every row exactly once, in order')
PY
# 4. An unmeasured row is reported as unmeasured.
out=$(python3 scripts/gate-schedule.py --store "$store" --from 11 --to 13 --unmeasured 2>&1)
if ! grep -q '3 row(s) between 11 and 13 have no measurement' <<<"$out"; then
  fail "an unmeasured range was not reported as unmeasured: $out"
else
  echo "gate schedule: an unmeasured range is reported as unmeasured rather than assumed fast"
fi
# 5. The real store, if it is there, parses and its rows are inside the gate. The gate's own count is asked for rather than
# written down: a row whose whole purpose is that the count is not written down cannot carry one, and a store holding row 227
# against a written 226 was a false red waiting for the next full run (docs/DECISIONS.md entry 775).
if [ -f target/gate-row-times.txt ]; then
  rows=$(bash scripts/gate.sh --count 2>/dev/null | sed -n 's/^gate: \([0-9][0-9]*\) rows$/\1/p')
  [ -n "$rows" ] || fail "the gate did not print its row count, so the store cannot be checked against it"
  bad=$(python3 - "$rows" <<'PY'
import importlib.util
import sys
limit = int(sys.argv[1])
spec = importlib.util.spec_from_file_location('sched', 'scripts/gate-schedule.py')
sched = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sched)
times = sched.read_store('target/gate-row-times.txt')
print(' '.join(str(r) for r in times if r < 1 or r > limit))
PY
)
  if [ -n "$bad" ]; then
    fail "the real store has row(s) outside 1-$rows: $bad"
  else
    echo "gate schedule: the real store parses and every row in it is inside the gate"
  fi
else
  echo "gate schedule: no store yet, so the next gate run measures every row from the default and writes one"
fi

# 6. The merge line goes where the bundle reads it. The first version of that copy printed nothing and copied nothing, and
# the gate after it still needed the file copied by hand, so this case drives it against a record the row writes rather than
# against whatever the tree happens to hold - a check that reads the tree cannot prove the extraction (entry 776).
printf '## 42. A synthetic entry\n\nbody\n' > "$work/record.md"
printf 'gate: all rows passed (1 rows)\n' > "$work/merge.log"
# The destination is the row's own directory, not the machine's: a row that copies into /downloads can only pass on the host
# that has it, which is how this case redded two CI jobs while the gate here was green (docs/DECISIONS.md entry 777).
out=$(GATE_RECORD="$work/record.md" GATE_SHIP_DIR="$work/ship" bash -c 'mkdir -p "$GATE_SHIP_DIR" && bash scripts/gate-run.sh --ship-merge "$1"' _ "$work/merge.log" 2>&1) || true
if [ -f "$work/ship/42-merge.log" ] && grep -q "the merge line is also at $work/ship/42-merge.log" <<<"$out"; then
  echo "gate schedule: the merge line is copied to the directory the caller names, and the line says where it went"
else
  fail "the merge line was not copied to the path the bundle reads: $out"
fi
printf 'no headings here\n' > "$work/no-record.md"
out=$(GATE_RECORD="$work/no-record.md" bash scripts/gate-run.sh --ship-merge "$work/merge.log" 2>&1) || true
if grep -q 'no entry heading in' <<<"$out"; then
  echo "gate schedule: a record with no entry heading is refused by name rather than copying nothing"
else
  fail "a record with no entry heading was not refused by name: $out"
fi

# 7. The sweep removes what a killed row left behind and leaves a directory that is still young alone. The threshold is the
# thing that makes it safe, so the case proves both halves: one directory older than it goes, one younger stays (entry 778).
sweepdir=$work/sweep
mkdir -p "$sweepdir/tmp.old" "$sweepdir/tmp.young"
touch -d '2 hours ago' "$sweepdir/tmp.old"
out=$(TMPDIR="$sweepdir" GATE_SWEEP_MINUTES=45 bash scripts/gate-run.sh --sweep 2>&1) || true
if [ ! -d "$sweepdir/tmp.old" ] && [ -d "$sweepdir/tmp.young" ] && grep -q 'swept 1 temp director(ies) older than 45 minute(s)' <<<"$out"; then
  echo "gate schedule: a temp directory older than the threshold is swept, and one younger than it is left alone"
else
  fail "the sweep did not remove the old directory and keep the young one: $out"
fi

if [ "$failures" -ne 0 ]; then
  echo "gate schedule: $failures case(s) failed" >&2
  exit 1
fi
echo "gate schedule: the chunks come from measured times, an over-budget row stands alone, and an unmeasured row is said to be unmeasured"
