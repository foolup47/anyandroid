#!/usr/bin/env bash
# Run one CI row and append its output to the job's log, which the block guard reads (scripts/entry-blocks.py,
# docs/DECISIONS.md entry 98). The row fails the job exactly as it would have without the tee.
set -euo pipefail
: "${GATE_LOG:?GATE_LOG must be set to the file this job logs its rows to}"
# Rows run with core dumps off, so a row that ends a process does not leave a core file in the workspace. This
# does NOT decide whether the kernel sets the core-dumped bit in a wait status: a host whose core_pattern is a
# pipe attempts the dump regardless of this limit, so the bit can be set with the limit at 0, which is what the
# runner did (docs/DECISIONS.md entries 107 and 108). Rows therefore print the signal and the exit code on the
# lines entries quote, and the raw wait status on lines of their own. Windows has no such limit; harmless there.
ulimit -c 0 2>/dev/null || true
echo "==== $*" | tee -a "$GATE_LOG"
"$@" 2>&1 | tee -a "$GATE_LOG"
