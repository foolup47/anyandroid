#!/usr/bin/env bash
# No shell script in the tree pipes into `grep -q`, which is the shape that dies of SIGPIPE under `set -o pipefail`.
#
# `echo "$x" | grep -q pat` passes alone and fails in the gate, because whether the write completes depends on whether
# the output fits the pipe buffer before the reader exits. That is how scripts/row-unsafe-safety-docs.sh went red with
# "write error: Broken pipe" while its own assertions all held (docs/DECISIONS.md entry 345). The fix in every case was
# a here-string; this row keeps the shape out of the tree.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."

python3 scripts/pipe-closure.py --strict
echo "pipe closure: no script pipes into grep -q, so no row can die of a writer's SIGPIPE"
