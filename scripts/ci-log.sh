#!/usr/bin/env bash
# Run one CI row and append its output to the job's log, which the block guard reads (scripts/entry-blocks.py,
# docs/DECISIONS.md entry 98). The row fails the job exactly as it would have without the tee.
set -euo pipefail
: "${GATE_LOG:?GATE_LOG must be set to the file this job logs its rows to}"
# Rows run with core dumps off. On unix the raw wait status a child reports carries 0x80 when the kernel also
# wrote a core, so the same ending reads 134 on a host that allows core dumps and 6 on one that does not; an
# entry quoting that number has to quote one that reproduces everywhere (docs/DECISIONS.md entry 107). Windows
# has no such limit, and the line is harmless there.
ulimit -c 0 2>/dev/null || true
echo "==== $*" | tee -a "$GATE_LOG"
"$@" 2>&1 | tee -a "$GATE_LOG"
