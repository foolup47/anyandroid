#!/bin/bash
# Does a step that blocks get killed with a line saying what it was waiting for? (docs/DECISIONS.md entry 731)
#
# The defect: on the Windows hosts the shim build spent a row's entire six-hundred-second budget printing nothing between start
# and the kill, and three other rows died with it. A row that reports a missing artifact and nothing else has lost the reason.
#
# What this row drives, on scripts/bounded.sh:
#   1. a command that finishes: the status is its own, and a line says what ran, how long it took and how much it printed;
#   2. a command that blocks: it is killed at the bound, exits 124, and the line names the bound, the step and the output count;
#   3. a command that prints and then blocks: its output survives, because the last line quoted on the timeout is the evidence;
#   4. a bound that is not a number: refused with a line saying so, rather than silently running unbounded.
#
# It can fail for the reason it names: if the bound stops being applied, case 2 runs to completion and exits 0 instead of 124.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

failures=0
# A pattern match rather than `printf | grep -q`: the reader closes the pipe on a match and the writer dies of SIGPIPE under
# `set -o pipefail` (docs/DECISIONS.md entry 731, and the row that enforces it).
has() { case "$1" in *$2*) return 0 ;; *) return 1 ;; esac; }
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

rc=0
out=$(bash scripts/bounded.sh 20 "a command that finishes" sh -c 'echo one; echo two' 2>&1) || rc=$?
if [ "$rc" -eq 0 ] && has "$out" 'status 0 and 2 line(s)'; then
  echo "bounded: a command that finishes keeps its status and its output, and the line says how long and how much"
else
  echo "bounded: FAILED: a finishing command was reported as '$out' with status $rc" >&2
  failures=$((failures + 1))
fi

rc=0
out=$(bash scripts/bounded.sh 1 "a step that blocks" sleep 30 2>&1) || rc=$?
if [ "$rc" -eq 124 ] && has "$out" 'a step that blocks did not finish in 1 s and was killed'; then
  echo "bounded: a step that blocks is killed at the bound and the line names the step and the bound"
else
  echo "bounded: FAILED: a blocking step came back with status $rc and '$out'" >&2
  failures=$((failures + 1))
fi

rc=0
out=$(bash scripts/bounded.sh 1 "a step that prints then blocks" sh -c 'echo the last thing it said; sleep 30' 2>&1) || rc=$?
if [ "$rc" -eq 124 ] && has "$out" 'the last thing it said'; then
  echo "bounded: a step that prints and then blocks keeps its output, and the timeout line quotes the last of it"
else
  echo "bounded: FAILED: the output of a blocked step was lost, status $rc" >&2
  failures=$((failures + 1))
fi

rc=0
out=$(bash scripts/bounded.sh notanumber "a step with no bound" true 2>&1) || rc=$?
if [ "$rc" -eq 2 ] && has "$out" 'is not a number of seconds'; then
  echo "bounded: a bound that is not a number is refused rather than ignored"
else
  echo "bounded: FAILED: a bad bound was accepted, status $rc" >&2
  failures=$((failures + 1))
fi

# The case that broke the first bound: a command that starts a descendant, leaves it holding stdout, and exits at once. With a
# pipe the shell waits on the reader and the descendant's lifetime is the cost; waiting on `timeout` means waiting on the
# command, which exited (docs/DECISIONS.md entry 731).
started=$SECONDS
out=$(bash scripts/bounded.sh 1 "a descendant holding stdout" bash -c 'sleep 20 & echo started; exit 0' 2>&1)
took=$((SECONDS - started))
if [ "$took" -le 3 ] && has "$out" 'started'; then
  echo "bounded: a descendant left holding stdout costs nothing, and the command's own output is printed ($took s)"
else
  echo "bounded: FAILED: a descendant holding stdout cost $took s, so the shell waited on something other than the command" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "bounded: $failures case(s) failed" >&2
  exit 1
fi
echo "bounded: a step that blocks is bounded, named and quoted, and a step that finishes reports its own status"
