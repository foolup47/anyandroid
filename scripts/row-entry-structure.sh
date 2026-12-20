#!/bin/bash
# Does the newest entry hold together as an entry - numbering, title, closer, and no paragraph that belongs to another?
#
# Four defects of shape were found by a reader on one evening (docs/DECISIONS.md entry 617): a section numbering gap, a
# paragraph that landed in the wrong entry three hundred entries away, a title asserting a framing the body had
# retracted, and a closer calling a figure unmeasured while the entry printed it. A reader finds these once; a row finds
# them every time.
#
# The row is only worth having if it fails for each reason it names, so it runs the checker against one modified copy per
# defect and requires every one to be refused, and against the document itself and requires it to pass.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
doc=${1:-docs/DECISIONS.md}
work=${2:-$(mktemp -d)}
mkdir -p "$work"
failures=0
fail() { echo "entry structure: FAILED: $1"; failures=$((failures + 1)); }

if python3 scripts/entry-structure.py "$doc" > "$work/document.txt" 2>&1; then
  tail -1 "$work/document.txt"
else
  sed 's/^/entry structure: /' "$work/document.txt"
  fail "the document itself does not pass the structural checks"
fi

if ! python3 scripts/entry-structure-mutations.py "$doc" "$work" > "$work/mutations.txt" 2>&1; then
  sed 's/^/entry structure: /' "$work/mutations.txt"
  fail "the mutations could not be built, so nothing below was tested"
else
  grep '^entry structure mutation' "$work/mutations.txt"
  for name in stray gap twice title closer; do
    copy="$work/$name.md"
    if [ ! -f "$copy" ]; then
      fail "the $name copy was not written, so its defect was not tested"
      continue
    fi
    if python3 scripts/entry-structure.py "$copy" > "$work/$name.txt" 2> "$work/$name.err"; then
      fail "the $name copy was accepted, so the checker does not catch that defect"
    else
      status=$?
      # A refusal names a check and exits 1; a crash does not, and the two are different failures. On Windows these
      # copies crashed instead of being refused, and the row could not tell the difference because both arrived as "no
      # reason found" (docs/DECISIONS.md entry 646). The crash is now its own line, with the exit status and the last
      # lines of the traceback, so a gate host that nobody can open still says what happened.
      reason=$(grep -m1 'FAILED:' "$work/$name.txt" | sed 's/^entry structure: FAILED: //' || true)
      if [ "$status" -ne 1 ] || [ -s "$work/$name.err" ] || [ -z "$reason" ]; then
        fail "the $name copy CRASHED rather than being refused: exit $status, stderr: $(tail -3 "$work/$name.err" | tr '\n' ' ')"
        continue
      fi
      echo "entry structure: the $name copy was refused: $reason"
    fi
  done
fi

if [ "$failures" -ne 0 ]; then
  echo "entry structure: $failures failure(s)"
  exit 1
fi
echo "entry structure: the document passes and all five defects were refused"
