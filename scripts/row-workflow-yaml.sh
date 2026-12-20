#!/usr/bin/env bash
# Every workflow file has to load the way GitHub loads it. A file with two identical keys in one mapping is rejected
# whole, with zero jobs, and PyYAML's default loader hides that by keeping the last one - which is how a step with
# four `run:` lines sat in this repository while every parity check passed (docs/DECISIONS.md entry 294).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

out=$(python3 scripts/workflow-dup-keys.py .github/workflows) || {
  echo "workflow yaml: a workflow file GitHub would reject"
  echo "$out"
  exit 1
}
echo "$out"
