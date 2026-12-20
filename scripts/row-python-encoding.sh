#!/bin/bash
# Every text open() names its encoding (docs/DECISIONS.md entry 648).
#
# The row runs the checker over the tree, then proves the checker fires: a temporary tree with one bad open must be
# refused, and the refusal must name the file and the line. A lint that cannot fail is the defect it was written against.
set -euo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "python encoding: FAILED: $1"; failures=$((failures + 1)); }

if python3 scripts/python-encoding-check.py scripts crates .github > /tmp/.python-encoding.out 2>&1; then
  tail -1 /tmp/.python-encoding.out
else
  sed 's/^/python encoding: /' /tmp/.python-encoding.out | head -20
  fail "the tree has text opens without an encoding"
fi

work=$(mktemp -d)
mkdir -p "$work/scripts"
printf 'import io\nio.open("x")\n' > "$work/scripts/probe.py"
printf 'open("y")\n' > "$work/scripts/probe2.py"
if python3 scripts/python-encoding-check.py "$work/scripts" > "$work/out.txt" 2>&1; then
  fail "the checker accepted a file whose open() names no encoding, so it cannot catch the defect it exists for"
else
  reason=$(grep -m1 'without an encoding' "$work/out.txt" || true)
  if [ -z "$reason" ]; then
    fail "the checker refused the probe without naming the file and the line"
  else
    echo "python encoding: the probe was refused: $reason"
  fi
fi
rm -rf "$work"

if [ "$failures" -ne 0 ]; then
  echo "python encoding: $failures failure(s)"
  exit 1
fi
echo "python encoding: every text open() in the tree names an encoding, and a file that does not is refused with its line"
