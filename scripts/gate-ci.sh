#!/bin/bash
# The full gate on this host, in chunks, on one log, merged - so the Linux half of an entry's claim is produced by a run
# rather than by the shell of whoever cut the bundle (docs/DECISIONS.md entry 482).
#
# Why it exists: for every bundle before 482 the Linux gate line rested on a local run nobody else could check, and a
# chunked pass assembled from several logs could only be reconstructed from the message that carried it. Here the whole
# pass writes to one log, in order, and the merge reads that log, so a reader can hand the log to `scripts/gate.sh
# --merge` and get the same line.
#
#   bash scripts/gate-ci.sh            -> every row, in chunks of GATE_CI_CHUNK (default 25), then the merge
#   bash scripts/gate-ci.sh --plan     -> the chunk ranges and the count they tile, running no row
set -euo pipefail
cd "$(dirname "$0")/.."
log=${GATE_LOG:-/tmp/gate-ci.log}
chunk=${GATE_CI_CHUNK:-25}
count=$(GATE_COUNT_ONLY=1 bash scripts/gate.sh --count | sed -n 's/^gate: \([0-9][0-9]*\) rows$/\1/p')
if [ -z "$count" ]; then
  echo "gate-ci: the row count could not be read from scripts/gate.sh, so no chunk plan can be made"
  exit 1
fi
plan=""
start=1
while [ "$start" -le "$count" ]; do
  end=$((start + chunk - 1))
  if [ "$end" -gt "$count" ]; then end=$count; fi
  plan="$plan $start:$end"
  start=$((end + 1))
done
chunks=$(wc -w <<<"$plan")
if [ "${1:-}" = "--plan" ]; then
  echo "gate-ci: $count row(s) in $chunks chunk(s):$plan"
  exit 0
fi
: > "$log"
echo "gate-ci: $count row(s) in $chunks chunk(s), every row logging to $log"
bad=0
for range in $plan; do
  GATE_LOG="$log" bash scripts/gate.sh --rows "$range" || bad=1
done
bash scripts/gate.sh --merge "$log" || bad=1
exit "$bad"
