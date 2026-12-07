#!/usr/bin/env bash
# Run one CI row and append its output to the job's log, which the block guard reads (scripts/entry-blocks.py,
# docs/DECISIONS.md entry 98). The row fails the job exactly as it would have without the tee.
set -euo pipefail
: "${GATE_LOG:?GATE_LOG must be set to the file this job's rows are logged to}"
echo "==== $*" | tee -a "$GATE_LOG"
"$@" 2>&1 | tee -a "$GATE_LOG"
