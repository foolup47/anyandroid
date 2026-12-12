#!/usr/bin/env bash
# An entry cited is an entry that exists. The tree cited entry 296 in three files before 296 was written, and the fence
# guards could not see it: they check that an entry carrying a fence is in a guard list, not that a citation resolves
# to an entry at all (docs/DECISIONS.md entry 296).
set -euo pipefail
cd "$(dirname "$0")/.."

out=$(python3 scripts/entry-citations.py .) || {
  echo "entry citations: a citation names an entry the document does not define"
  echo "$out"
  exit 1
}
echo "$out"
