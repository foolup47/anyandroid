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
set -euo pipefail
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
    if python3 scripts/entry-structure.py "$copy" > "$work/$name.txt" 2>&1; then
      fail "the $name copy was accepted, so the checker does not catch that defect"
    else
      reason=$(grep -m1 'FAILED:' "$work/$name.txt" | sed 's/^entry structure: FAILED: //' || true)
      if [ -z "$reason" ]; then
        fail "the $name copy was refused without naming a check, which is a crash rather than a refusal"
        sed 's/^/entry structure: /' "$work/$name.txt" | tail -3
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
