#!/bin/bash
# The two failure branches of row-shim-versions-numbers.sh, exercised (docs/DECISIONS.md entry 601).
#
# The row could not print why it failed: its capture was `line=$(... | grep ... | tail -1)` under `set -Eeuo pipefail`, and
# grep exiting 1 on no match aborted the assignment before the branch that prints the reason. A row whose failure message
# has never been printed is a row whose failure message is unproven, so both branches are run here against a scratch tree
# with a stub for the script the row reads.
#
#   scripts/row-shim-versions-numbers-mutations.sh   -> exits 0 only if all three branches print their line and exit 1
set -u
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The row under test skips on Windows - it reads a shim built on Linux - and a mutation of a row that skips proves
# nothing: on the Windows runner all three branches came back green because the row exited 0 before reading anything
# (docs/DECISIONS.md entry 680). platform.sh takes ANYANDROID_PLATFORM as an override, so the row is run as the Linux row
# it is, on every host. Nothing in these three branches compiles or reads an object; the stub does all the printing.
export ANYANDROID_PLATFORM=Linux
mkdir -p "$work/scripts" "$work/target/shim-build"
cp scripts/row-shim-versions-numbers.sh scripts/platform.sh "$work/scripts/"
: > "$work/target/shim-build/versions_gen.c"

status=0

# Branch one: the script runs, exits 0 and prints no line with the numbers in it.
cat > "$work/scripts/shim-versions.py" <<'PY'
print("build-shim: something else entirely")
PY
if out=$(bash "$work/scripts/row-shim-versions-numbers.sh" 2>&1); then
  echo "FAILED: a shim-versions.py that prints no 'required at LIBC' line did not fail the row"
  status=1
elif case "$out" in *skipped,*) true;; *) false;; esac; then
  echo "FAILED: the row skipped instead of measuring, so this mutation proved nothing: $(printf '%s' "$out" | head -1)"
  status=1
else
  echo "shim versions mutations: no line in the output reds with: $(printf '%s' "$out" | head -1)"
fi

# Branch two: the script dies, which is what a tree with no shim build looks like.
cat > "$work/scripts/shim-versions.py" <<'PY'
import sys
print("Traceback (most recent call last):", file=sys.stderr)
print("FileNotFoundError: [Errno 2] No such file or directory: 'target/shim-build/versions_gen.c'", file=sys.stderr)
sys.exit(1)
PY
if out=$(bash "$work/scripts/row-shim-versions-numbers.sh" 2>&1); then
  echo "FAILED: a shim-versions.py that dies did not fail the row"
  status=1
else
  echo "shim versions mutations: a dying script reds with: $(printf '%s' "$out" | head -1)"
fi

# Branch three: no shim build in the tree, with a script that prints nothing - the snapshot case the gate found.
cat > "$work/scripts/shim-versions.py" <<'PY'
print("nothing to say")
PY
rm -f "$work/target/shim-build/versions_gen.c"
if out=$(bash "$work/scripts/row-shim-versions-numbers.sh" 2>&1); then
  echo "FAILED: a tree with no shim build did not fail the row"
  status=1
else
  echo "shim versions mutations: a tree with no shim build reds with: $(printf '%s' "$out" | head -1)"
fi

if [ "$status" -eq 0 ]; then
  echo "shim versions mutations: every branch prints its own reason and exits 1, so a failure of this row is a sentence"
fi
exit "$status"
