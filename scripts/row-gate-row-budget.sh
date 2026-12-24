#!/bin/bash
# Does a row that runs past its budget get killed, named and counted?
#
# The budget in scripts/gate-step.sh is a guard, and a guard whose failure path nothing runs is a claim
# (docs/DECISIONS.md entry 441). This row gives one step a one-second budget and a five-second body, and requires the
# line the gate prints, the failure counter, and the name in the summary's failure list.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT
failures=0
fail() { echo "gate row budget: FAILED: $1"; failures=$((failures + 1)); }
(
  GATE_LOG=$log
  GATE_ROW_BUDGET=1
  # This is a nested run, not one of the gate's rows: it prints no ordinal, so a shipment check that reads the log's
  # ordinals sees only the gate's own rows (docs/DECISIONS.md entry 745).
  unset GATE_ORDINALS
  . scripts/gate-step.sh
  step bash -c 'sleep 5'
  printf 'failed=%s\n' "$failed" > "$log.counts"
  printf 'names=%s\n' "$failed_names" >> "$log.counts"
)
counts=$(cat "$log.counts" 2>/dev/null || echo "nothing")
# The line carries the row's name, its budget and how long it actually ran, since 679: a timeout in the log has to be
# distinguishable from a timeout someone remembers (docs/DECISIONS.md entry 679).
if ! grep -qE '==== FAILED \(row budget 1s, elapsed [0-9]+s\): bash -c sleep 5' "$log"; then
  fail "the budget did not print its own failure line; the log holds: $(tail -3 "$log" | paste -sd' | ' -)"
fi
case "$counts" in
  *"failed=1"*) : ;;
  *) fail "the budget did not count the row as failed ($counts)" ;;
esac
case "$counts" in
  *"names="*"over 1s"*) : ;;
  *) fail "the summary's failure list does not name the row as over its budget ($counts)" ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "gate row budget: a row that ran past its one-second budget was killed, printed '==== FAILED (row budget 1s, elapsed Ns)', counted as failed and named in the summary"
