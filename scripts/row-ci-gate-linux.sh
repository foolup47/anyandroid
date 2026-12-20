#!/bin/bash
# The Linux gate runs in CI, on the pushed sha, as a job that chunks the gate and merges the chunks (docs/DECISIONS.md
# entry 482). Before this, the Linux half of every entry's claim rested on a local run nobody else could check: the CI
# `linux` job runs clippy and the tests, and the fixture job runs clippy, so the gate itself never ran there.
#
# Four things, each proved able to fail: the job is in the workflow and calls scripts/gate-ci.sh; deleting the job from a
# copy of the workflow makes the same check refuse it; the chunk plan tiles every row exactly once; and the tiling check
# itself refuses a plan with a gap.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "ci gate linux: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

job_block() {
  awk -v job="  $2:" '$0 == job { inside = 1; print; next } inside && /^  [A-Za-z0-9_-]+:$/ { inside = 0 } inside { print }' "$1"
}
without_job() {
  awk -v job="  $2:" '$0 == job { inside = 1; next } inside && /^  [A-Za-z0-9_-]+:$/ { inside = 0 } !inside { print }' "$1"
}
job_calls_the_script() {
  local found
  found=$(job_block "$1" gate-linux | grep -cE '^[[:space:]]*run: bash scripts/gate-ci\.sh$') || true
  [ "${found:-0}" -ge 1 ]
}
# The chunk plan has to cover every row once: the ranges start at 1, each begins where the last ended, and the last ends
# at the count.
tiles() {
  local count=$1 ranges=$2 start=1 r a b
  for r in $ranges; do
    a=${r%:*}
    b=${r#*:}
    if [ "$a" != "$start" ]; then return 1; fi
    if [ "$b" -lt "$a" ]; then return 1; fi
    start=$((b + 1))
  done
  [ "$start" -eq $((count + 1)) ]
}

workflow=.github/workflows/ci.yml
if job_calls_the_script "$workflow"; then
  echo "ci gate linux: the workflow's gate-linux job runs bash scripts/gate-ci.sh, so the pushed sha gets the chunked Linux gate from a run"
else
  fail "the workflow's gate-linux job does not run bash scripts/gate-ci.sh, so the Linux gate line is still only a local run"
fi
without_job "$workflow" gate-linux > "$work/ci-without.yml"
if job_calls_the_script "$work/ci-without.yml"; then
  fail "the job check passed a workflow with the gate-linux job deleted, so it cannot fail for the reason it names"
else
  echo "ci gate linux: mutation - the same check refused a copy of the workflow with the gate-linux job deleted, so it can fail for the reason it names"
fi

# The log's directory is created before the log is truncated: on a fresh checkout target/ does not exist, and the first run
# of this job died there before a row ran (docs/DECISIONS.md entry 483).
if GATE_LOG="$work/no-such-dir/nested/gate-ci.log" bash scripts/gate-ci.sh --prepare >/dev/null 2>&1 && [ -f "$work/no-such-dir/nested/gate-ci.log" ]; then
  echo "ci gate linux: the script created a log in a directory that did not exist, so a fresh checkout's missing target/ does not stop it"
else
  fail "the script could not create a log in a directory that did not exist, so a fresh checkout's missing target/ stops it before a row runs"
fi
python3 - "$PWD/scripts/gate-ci.sh" "$work/gate-ci-no-mkdir.sh" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
line = 'mkdir -p "$(dirname "$log")"\n'
assert text.count(line) == 1, "the line this mutation removes is not there once"
open(dst, "w", encoding="utf-8").write(text.replace(line, "", 1))
INNER
if GATE_LOG="$work/also-missing/nested/gate-ci.log" bash "$work/gate-ci-no-mkdir.sh" --prepare >/dev/null 2>&1; then
  fail "a copy of the script without the mkdir prepared a log in a missing directory, so the check above cannot fail for the reason it names"
else
  echo "ci gate linux: mutation - the same script with the mkdir removed fails the same command, so the mkdir is what makes it work"
fi

plan=$(bash scripts/gate-ci.sh --plan)
count=$(GATE_COUNT_ONLY=1 bash scripts/gate.sh --count | sed -n 's/^gate: \([0-9][0-9]*\) rows$/\1/p')
plan_count=$(sed -n 's/^gate-ci: \([0-9][0-9]*\) row(s) in .*$/\1/p' <<<"$plan")
ranges=$(sed -n 's/^gate-ci: [0-9][0-9]* row(s) in [0-9][0-9]* chunk(s)://p' <<<"$plan")
echo "ci gate linux: the plan is$ranges"
if [ "${plan_count:-}" != "$count" ]; then
  fail "the plan says ${plan_count:-nothing} row(s) and scripts/gate.sh counts ${count:-nothing}, so the plan was not made from this gate"
elif tiles "$count" "$ranges"; then
  echo "ci gate linux: the chunk plan tiles rows 1..$count exactly once each"
else
  fail "the chunk plan does not tile rows 1..$count, so a run of it would leave a row unmeasured or measure one twice"
fi
if tiles 10 "1:5 7:10"; then
  fail "the tiling check passed a plan with a gap, so it cannot fail for the reason it names"
else
  echo "ci gate linux: mutation - the tiling check refused a plan with a gap, so it can fail for the reason it names"
fi
if tiles 10 "1:5 6:10"; then
  echo "ci gate linux: a plan that does tile 1..10 is accepted, so the tiling check is not refusing every plan"
else
  fail "the tiling check refused a plan that tiles 1..10, so it would refuse a good plan"
fi

if [ "$failures" -ne 0 ]; then
  echo "ci gate linux: verdict - $failures check(s) failed"
  exit 1
fi
echo "ci gate linux: the workflow runs the chunked Linux gate on the pushed sha, its plan covers every row once, and each check here refuses what it should"
