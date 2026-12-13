#!/usr/bin/env bash
# No entry quotes a string that no run produced, and every replacement string is really there.
#
# An entry that invents a quote is the same defect as a row that asserts a sentence about one host: a claim with nothing
# behind it, in a document whose job is to be checkable (docs/DECISIONS.md entries 344, 346 and 347).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."

python3 scripts/record-honesty.py --strict
echo "record honesty: no entry quotes a string that no run produced"
