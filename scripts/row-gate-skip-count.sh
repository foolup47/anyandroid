#!/usr/bin/env bash
# The gate's last line is the sentence every entry and commit message quotes, so the counting behind it is proved by a
# row rather than by whoever last tried it by hand (docs/DECISIONS.md entry 285).
#
# Three stubs, in a subshell of their own: one prints a skip line, one prints nothing, one prints ordinary output and
# a line that only looks like a skip but is not at the start of the line. The summary must count exactly one skip, name
# it, and count all three rows.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
export GATE_LOG=$d/gate.log
: > "$GATE_LOG"

printf '#!/bin/sh\necho "a5 sha256: skipped, the APK could not be fetched"\n' > "$d/skip.sh"
printf '#!/bin/sh\ntrue\n' > "$d/quiet.sh"
printf '#!/bin/sh\necho "row parity: rows in scripts/gate.sh 86"\necho "note: a5 sha256: skipped, quoted inside a line, which is not a skip"\n' > "$d/noise.sh"
chmod +x "$d/skip.sh" "$d/quiet.sh" "$d/noise.sh"

out=$(
  set -euo pipefail
  . scripts/gate-step.sh
  step "$d/skip.sh"
  step "$d/quiet.sh"
  step "$d/noise.sh"
  gate_summary
)

want="gate: all rows passed (3 rows, 1 skipped: a5 sha256)"
got=$(printf '%s\n' "$out" | tail -1)
if [ "$got" != "$want" ]; then
  echo "gate skip count: the summary was"
  printf '  %s\n' "$got"
  echo "gate skip count: and it should have been"
  printf '  %s\n' "$want"
  exit 1
fi
# The rows' own output has to be in the log as well: a counter that reads output the log does not carry is a counter
# reading something else.
grep -q '^a5 sha256: skipped, the APK could not be fetched$' "$GATE_LOG" || {
  echo "gate skip count: the skip line the counter read is not in the log"; exit 1; }
grep -q '^note: a5 sha256: skipped' "$GATE_LOG" || {
  echo "gate skip count: the noise line the counter must ignore is not in the log"; exit 1; }
echo "gate skip count: $got"
