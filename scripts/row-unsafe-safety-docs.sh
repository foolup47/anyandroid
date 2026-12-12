#!/usr/bin/env bash
# Every public unsafe function documents its safety contract, or is on the checked-in baseline. A ratchet: the row
# fails when the population grows and when a baseline entry has been resolved and not removed, so the count only moves
# one way (docs/DECISIONS.md entry 298).
set -euo pipefail
cd "$(dirname "$0")/.."

out=$(python3 scripts/unsafe-safety-docs.py .) || {
  echo "unsafe safety docs: the population moved against the baseline"
  echo "$out"
  exit 1
}
echo "$out" | tail -1
