#!/usr/bin/env bash
# An entry cited is an entry that exists. The tree cited entry 296 in three files before 296 was written, and the fence
# guards could not see it: they check that an entry carrying a fence is in a guard list, not that a citation resolves
# to an entry at all (docs/DECISIONS.md entry 296).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

out=$(python3 scripts/entry-citations.py .) || {
  echo "entry citations: a citation names an entry the document does not define"
  echo "$out"
  exit 1
}
echo "$out"
