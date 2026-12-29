#!/bin/bash
# The relocation reader's own cases, run where the gate runs: a value inside an executable range is named with the symbol
# that wrote it, a slot holding the destination is named, and a call with no range is refused rather than answering that
# nothing landed in code (docs/DECISIONS.md entry 850).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

out=$(python3 scripts/reloc-slots.py --self-test 2>&1) || {
  echo "reloc slots: FAILED: the reader's own cases did not pass, and its own words are:" >&2
  printf '%s\n' "$out" | sed 's/^/reloc slots:   /' >&2
  exit 1
}
printf '%s\n' "$out" | sed 's/^/reloc slots: /'
