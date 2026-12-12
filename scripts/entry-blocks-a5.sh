#!/usr/bin/env bash
# The A5 block in entry 282 is checked against the gate log when the A5 row ran, and not checked when it skipped.
#
# The row is allowed to skip - no network, no cache - and must never fail the gate for that reason. A block check that
# failed on a skipped row would do exactly that, so the two are tied together here, in one place, and the skip is
# printed rather than implied by silence (docs/DECISIONS.md entry 283).
set -euo pipefail
cd "$(dirname "$0")/.."
log=$1
if grep -q '^a5 sha256: skipped,' "$log"; then
  echo "entry blocks 282: not checked, the A5 row skipped and said why in this log"
  exit 0
fi
python3 scripts/entry-blocks.py docs/DECISIONS.md "$log" --kind log --entry 282
