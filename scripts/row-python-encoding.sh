#!/bin/bash
# Every text open() names its encoding (docs/DECISIONS.md entry 648).
#
# The row runs the checker over the tree, then proves the checker fires: a temporary tree with one bad open must be
# refused, and the refusal must name the file and the line. A lint that cannot fail is the defect it was written against.
set -Eeuo pipefail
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
# The probe the first version of this lint was missing: a method call that happens to be named `open` must NOT be flagged.
# A lint whose only self-test is the positive case will keep manufacturing false positives, and "fixing" them is how this
# one put an invalid argument into a ZipFile call (docs/DECISIONS.md entry 648).
mkdir -p "$work/scripts3"
printf 'import io\nio.open("x")\n' > "$work/scripts3/ioopen.py"
if python3 scripts/python-encoding-check.py "$work/scripts3" > "$work/ioopen.txt" 2>&1; then
  fail "the checker accepted io.open() with no encoding, and io.open is the builtin under another name"
else
  reason=$(grep -m1 'without an encoding' "$work/ioopen.txt" || true)
  if [ -z "$reason" ]; then
    fail "the checker refused io.open() without naming the file and the line"
  else
    echo "python encoding: the io.open probe was refused: $reason"
  fi
fi
mkdir -p "$work/scripts2"
printf 'import zipfile\nz = zipfile.ZipFile("a.zip")\nz.open("x")\n' > "$work/scripts2/method.py"
if python3 scripts/python-encoding-check.py "$work/scripts2" > "$work/method.txt" 2>&1; then
  echo "python encoding: a method call named open is not flagged, which is the scope this lint claims"
else
  sed 's/^/python encoding: /' "$work/method.txt" | head -5
  fail "the checker flagged a method call named open, which takes no encoding and is out of scope"
fi
rm -rf "$work"

if [ "$failures" -ne 0 ]; then
  echo "python encoding: $failures failure(s)"
  exit 1
fi
echo "python encoding: every text open() in the tree names an encoding, and a file that does not is refused with its line"
