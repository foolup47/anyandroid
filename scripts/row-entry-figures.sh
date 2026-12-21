#!/bin/bash
# Does the newest entry state the figures the rows print now?
#
# The defect: three cuts in a row carried a number from an earlier tree, because the numbers were typed into a paragraph by
# hand from a terminal and the tree kept moving after them. 676 quoted 675's translator census; 677's first cuts carried a
# pair count of 329/121/208 and 53 b5c cases and 59 crate tests, all of which the last two fixes moved (docs/DECISIONS.md
# entry 677). The fix is not the instance but the class: the entry carries a generated block, and this row regenerates it.
#
# It can fail for the reason it names, and that was proved rather than assumed: editing a single figure in the committed
# block reds this row with the key and both values, and deleting the block reds it naming the entry. When the object is not
# on the host the object-derived keys cannot be regenerated, and the row says so in its accept line instead of passing
# silently - a check that certifies a figure it did not measure is the defect this row exists for.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
exec python3 scripts/entry-figures.py --check
