#!/usr/bin/env bash
# The record gate: the rows whose subject is `docs/DECISIONS.md`, run together, after the entry is final, against their own
# log (docs/DECISIONS.md entry 806).
#
# Why it is a second gate rather than a chunk order. The executable tree is hashed with the record left out - the record
# carries the entry that states the hash, so it cannot be part of what that hash certifies - and the entry is written last.
# A pass therefore cannot certify the entry it is part of: every cut before this one shipped a log whose record rows had read
# a record that did not yet contain the entry the log was evidence for, and three of them read a different number of
# headings from the bundle's (801: 393 read against 391; 803: 394 against 393; 804: 397 against 394).
#
# So the two gates certify two things. `scripts/gate.sh` certifies the executable tree and never asks the record for a
# verdict. This one certifies the record, runs unchunked, and writes `target/record-gate.log` with a marker naming both the
# tree and how many headings it read, then one summary line. The entry quotes both.
#
# Usage: bash scripts/record-gate.sh [--list]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

ROWS=(
  "python3 scripts/row-entry-newest-block.py"
  "python3 scripts/entry-cold-gate.py"
  "bash scripts/row-entry-citations.sh"
  "python3 scripts/row-entry-history.py"
  "bash scripts/row-entry-quote-identities.sh"
  "bash scripts/row-entry-numbers.sh"
  "python3 scripts/row-entry-numstat.py"
  "bash scripts/row-entry-claims.sh"
  "bash scripts/row-entry-figures.sh"
  "bash scripts/row-entry-structure.sh"
  "bash scripts/row-entry-names-code.sh"
  "bash scripts/row-entry-tree-corrections.sh"
  "python3 scripts/row-entry-fence-list-parity.py"
  "bash scripts/row-entry-block-supersessions.sh"
  "python3 scripts/entry-tree-hash.py"
  "python3 scripts/entry-fence-coverage.py --strict"
  "bash scripts/row-entry-blocks-guard.sh"
  "bash scripts/row-record-honesty.sh"
)

if [ "${1:-}" = "--list" ]; then
  printf '%s\n' "${ROWS[@]}"
  exit 0
fi

LOG=${RECORD_GATE_LOG:-target/record-gate.log}
mkdir -p "$(dirname "$LOG")"
: > "$LOG"
tree=$(python3 scripts/entry-tree-recipe.py HEAD 2>/dev/null | cut -d' ' -f1)
headings=$(grep -c '^## [0-9]*\. ' docs/DECISIONS.md || true)
record=$(sha256sum docs/DECISIONS.md | cut -c1-8)
printf 'record gate: tree %s record %s headings %s\n' "${tree:-unknown}" "${record:-unknown}" "${headings:-0}" | tee -a "$LOG"

failures=0
for row in "${ROWS[@]}"; do
  printf '==== %s\n' "$row" >> "$LOG"
  if GATE_LOG=${GATE_LOG:-target/gate.log} bash -c "$row" >> "$LOG" 2>&1; then
    printf 'row passed\n' >> "$LOG"
  else
    printf 'row FAILED (exit %s)\n' "$?" >> "$LOG"
    failures=$((failures + 1))
  fi
done
if [ "$failures" -ne 0 ]; then
  printf 'record gate: %d of %d row(s) failed, in %s\n' "$failures" "${#ROWS[@]}" "$LOG" | tee -a "$LOG"
  exit 1
fi
printf 'record gate: all %d row(s) passed over %s heading(s) at tree %s, in %s\n' "${#ROWS[@]}" "${headings:-0}" "${tree:-unknown}" "$LOG" | tee -a "$LOG"
