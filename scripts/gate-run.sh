#!/bin/bash
# Run the gate with chunks derived from measured row times, recording what each chunk took.
#
# Why: three runs in a row were lost to the fixed chunk list rather than to the tree (docs/DECISIONS.md entry 775). This
# script asks scripts/gate-schedule.py for the chunks, runs each under a timeout, records the measured time back into the
# store, and halves a chunk that is killed - so the schedule improves every run instead of being rediscovered by hand.
#
# It never truncates the log and never re-runs a range already in it: after a killed chunk it resumes at the row after the last
# complete marker, which is the one rule this evening cost three runs to learn.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
log=target/gate.log
store=target/gate-row-times.txt
budget=${GATE_BUDGET:-100}
limit=$((budget + 15))

# The newest entry number in the record, read by heading. `GATE_RECORD` is overridable so a row can prove this against a
# record it wrote, which is the difference between a check that names its reason and one that reads whatever the tree holds
# (docs/DECISIONS.md entry 776).
newest_entry() {
  grep -o '^## [0-9][0-9]*\.' "${GATE_RECORD:-docs/DECISIONS.md}" 2>/dev/null | tail -1 | tr -dc '0-9'
}

# Where the shipped files go. `/downloads` exists on the machine that writes the bundles and nowhere else, and a row that
# copies into it can only ever pass on that machine: the CI runners have no such directory, so the copy failed there and the
# row redded for the host rather than for the tree (docs/DECISIONS.md entry 777). The directory is a variable the caller can
# set, and the default is `/downloads` where it exists and `target` where it does not, so the copy happens everywhere and the
# line says where it went.
ship_dir() {
  if [ -n "${GATE_SHIP_DIR:-}" ]; then
    printf '%s' "$GATE_SHIP_DIR"
  elif [ -d /downloads ]; then
    printf '%s' /downloads
  else
    printf '%s' target
  fi
}

# Put the merge line where `scripts/bundle.sh` reads it: `<ship dir>/<entry>-merge.log`. The first version of this printed
# nothing and copied nothing, and the gate after it still needed the file copied by hand - a check that cannot fail for the
# reason it names. This one refuses by name when the record yields no entry and when the copy fails.
ship_merge() {
  local source=$1 entry target
  entry=$(newest_entry)
  if [ -z "$entry" ]; then
    echo "gate-run: FAILED: no entry heading in ${GATE_RECORD:-docs/DECISIONS.md}, so the merge line has nowhere named to go" >&2
    return 1
  fi
  target="$(ship_dir)/${entry}-merge.log"
  if ! cp "$source" "$target"; then
    echo "gate-run: FAILED: could not write $target, which is where scripts/bundle.sh reads the merge line" >&2
    return 1
  fi
  echo "gate-run: the merge line is also at $target, where scripts/bundle.sh reads it"
}

# A row that is killed cannot clean up after itself: its `mktemp -d` trap does not run, so a night of killed chunks leaves
# hundreds of directories behind - 772 of them holding 8.2 GB when this was found, and the box's rows drifting from 31s to
# 73s as it filled (docs/DECISIONS.md entry 777). The sweep is the gate's job because it covers rows that do not exist yet
# and rows that are already leaking. Only directories older than the threshold go, so a row running right now is never
# touched, and the line says how many and how much (docs/DECISIONS.md entry 778).
SWEEP_MINUTES=${GATE_SWEEP_MINUTES:-45}
sweep_stale_temp() {
  local root before after removed freed
  root=${TMPDIR:-/tmp}
  before=$(du -sk "$root" 2>/dev/null | cut -f1)
  removed=$(find "$root" -maxdepth 1 -name 'tmp.*' -type d -mmin +"$SWEEP_MINUTES" -print 2>/dev/null | wc -l)
  find "$root" -maxdepth 1 -name 'tmp.*' -type d -mmin +"$SWEEP_MINUTES" -exec rm -rf {} + 2>/dev/null || true
  # A row that makes its own worktree leaves it behind when the chunk is killed, the same way a killed row leaves a temp
  # directory: the worktree's registration outlives the directory, and a later `git worktree add` at the same path then fails.
  # Pruning here covers worktrees from rows that no longer exist as surely as the sweep covers their directories
  # (docs/DECISIONS.md entry 793).
  git worktree prune >/dev/null 2>&1 || true
  after=$(du -sk "$root" 2>/dev/null | cut -f1)
  freed=$(( (${before:-0} - ${after:-0}) / 1024 ))
  echo "gate-run: swept $removed temp director(ies) older than ${SWEEP_MINUTES} minute(s), freeing ${freed} MB"
}

once=0
detach=0
while [ $# -gt 0 ]; do
  case "$1" in
    --fresh) rm -f "$log" ;;
    # One chunk per invocation, so a caller with its own time limit can drive this script instead of being killed inside it.
    --once) once=1 ;;
    # A chunk of one row that cannot finish inside one command cannot be halved any further. Detaching is the answer at that
    # floor: the run continues on its own, appends to the log when the chunk finishes, and a later invocation polls the log
    # and carries on from the resume point - a detached run and a polled run are the same thing from the log's point of view
    # (docs/DECISIONS.md entry 775).
    --detach) detach=1 ;;
    --ship-merge) shift; ship_merge "$1" || exit 1; exit 0 ;;
    --sweep) sweep_stale_temp; exit 0 ;;
    *) echo "gate-run: unknown argument $1" >&2; exit 2 ;;
  esac
  shift
done
touch "$log"

last_complete() {
  # The highest row number that FINISHED, or 0 when none has. A marker is not a completion: a chunk killed mid-row leaves
  # the next row's header in the log with no output under it, and a resume that trusts markers skips that row - the log then
  # records a row that never ran, which is the gate lying about the tree (docs/DECISIONS.md entry 775). A row finished when
  # its `row elapsed` line or its skip line follows its header.
  python3 - "$log" <<'PY'
import sys
try:
    lines = open(sys.argv[1], encoding="utf-8", errors="replace").read().splitlines()
except OSError:
    print(0)
    raise SystemExit
last = 0
for i, line in enumerate(lines):
    if not line.startswith("==== ["):
        continue
    try:
        n = int(line[6:].split("/")[0])
    except ValueError:
        continue
    rest = lines[i + 1:]
    stop = next((j for j, one in enumerate(rest) if one.startswith("==== [")), len(rest))
    if any(one.startswith("row elapsed") or ": skipped," in one for one in rest[:stop]):
        last = max(last, n)
print(last)
PY
}

run_chunk() {
  local a=$1 b=$2 start elapsed rc attempt
  sweep_stale_temp
  start=$(date +%s)
  rc=0
  # The chunk writes to a file of its own and the log gets the result in one append, only when the chunk exits normally. A
  # killed attempt therefore leaves the log exactly as it was: no header for a row that did not finish, and a resume point
  # that is always the last row that genuinely finished. Before this, four killed attempts at row 55 left five identical
  # headers in the log, and the ordinal check could not see it because the duplicates were identical
  # (docs/DECISIONS.md entry 775).
  # The attempt starts as a copy of the log, because the rows that read the gate's log by GATE_LOG must see everything that
  # ran before this chunk and not only this chunk: an empty file made the figures row report that it had measured nothing.
  # The copy is the child's log; the real log is replaced by it only when the chunk exits normally.
  # The copy is for reading; the log itself is only ever appended to. Replacing it with the copy is what lost lines: two
  # drivers, or one driver and a stray, each copy the log at a different moment and each replace it, and the last `mv` wins
  # with everything appended between the copy and the replacement gone - which is how a pass printed `reading the gate's log
  # (19854 lines)` and shipped 14260 (docs/DECISIONS.md entry 807).
  # The resume point is read before and after, and a step backwards is the only thing a lost line can do to it: a log that
  # was replaced by an older copy has a lower last complete row than it had before the chunk. A run that never prints this
  # line has demonstrated that no replacement lost anything (docs/DECISIONS.md entry 807).
  local before after
  before=$(last_complete)
  attempt=$(mktemp)
  prior=0
  # `prior` is the copy's line count, taken straight after the copy: measured from the log instead, a log that grew
  # between the `cp` and the measurement would make the offset too large and the tail would skip lines this chunk wrote - a
  # silent loss with a different cause (docs/DECISIONS.md entry 807).
  if [ -f "$log" ]; then cp "$log" "$attempt"; prior=$(wc -l < "$attempt"); fi
  GATE_LOG="$attempt" timeout "$limit" bash scripts/gate.sh --rows "$a:$b" >/dev/null 2>&1 || rc=$?
  elapsed=$(( $(date +%s) - start ))
  if [ "$rc" -eq 0 ]; then
    # One append of the lines this chunk added, and the log keeps every line it had.
    tail -n +$((prior + 1)) "$attempt" >> "$log"
    rm -f "$attempt"
    after=$(last_complete)
    if [ "${after:-0}" -lt "${before:-0}" ]; then
      echo "gate-run: the log's last complete row moved backwards from $before to $after after rows $a-$b, which means the log was replaced by a copy older than the file it replaced"
      return 1
    fi
    python3 scripts/gate-schedule.py --record "$a" "$elapsed" >/dev/null 2>&1 || true
    # A chunk's time is shared across its rows: an approximation that converges as the chunks shrink.
    python3 - "$a" "$b" "$elapsed" "$store" <<'PY' || true
import sys
a, b, elapsed, store = int(sys.argv[1]), int(sys.argv[2]), float(sys.argv[3]), sys.argv[4]
per = elapsed / max(1, b - a + 1)
import subprocess
for row in range(a, b + 1):
    subprocess.run(['python3', 'scripts/gate-schedule.py', '--record', str(row), '%.2f' % per,
                    '--store', store], capture_output=True)
PY
    echo "gate-run: rows $a-$b passed in ${elapsed}s"
    return 0
  fi
  if [ "$rc" -eq 124 ] && [ "$a" -lt "$b" ]; then
    # Every row in the killed chunk gets the limit as its time, an upper bound, and the chunk is halved.
    python3 - "$a" "$b" "$limit" "$store" <<'PY' || true
import sys, subprocess
a, b, limit, store = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4]
for row in range(a, b + 1):
    subprocess.run(['python3', 'scripts/gate-schedule.py', '--record', str(row), limit, '--store', store],
                   capture_output=True)
PY
    rm -f "$attempt"
    local mid=$(( (a + b) / 2 ))
    echo "gate-run: rows $a-$b hit the ${limit}s limit after ${elapsed}s, halving"
    run_chunk "$a" "$mid"
    run_chunk "$((mid + 1))" "$b"
    return 0
  fi
  # A failure that hides its reason is the class this tree keeps removing, so the chunk's own log is kept and named rather
  # than deleted (docs/DECISIONS.md entry 775).
  cp "$attempt" target/gate-failed-chunk.log 2>/dev/null || true
  rm -f "$attempt"
  echo "gate-run: rows $a-$b did not pass (exit $rc) after ${elapsed}s; the chunk's log is target/gate-failed-chunk.log" >&2
  return 1
}

if [ "$detach" -eq 1 ]; then
  nohup bash "$0" >/tmp/gate-run-detached.out 2>&1 &
  echo "gate-run: detached as $!, writing /tmp/gate-run-detached.out and $log"
  exit 0
fi

while :; do
  done_row=$(last_complete)
  done_row=${done_row:-0}
  total=$(bash scripts/gate.sh --count 2>/dev/null | sed -n 's/^gate: \([0-9][0-9]*\) rows$/\1/p')
  total=${total:-0}
  [ "$done_row" -ge "$total" ] && break
  next=$(( done_row + 1 ))
  plan=$(python3 scripts/gate-schedule.py --from "$next" --budget "$budget" 2>/dev/null | head -1)
  [ -z "$plan" ] && break
  run_chunk "${plan%%:*}" "${plan##*:}"
  [ "$once" -eq 1 ] && exit 0
done

done_row=$(last_complete); done_row=${done_row:-0}
if [ "$done_row" -lt "$total" ]; then
  echo "gate-run: rows 1-$done_row are measured and $total are due, so this run is not finished; run it again to continue" >&2
  exit 1
fi
bash scripts/gate.sh --merge "$log" > /tmp/gate-merge.log 2>&1 || { cat /tmp/gate-merge.log; exit 1; }
ship_merge /tmp/gate-merge.log || exit 1
cat /tmp/gate-merge.log
