#!/bin/sh
# A corrected Executable tree line is a specific line, not a count.
#
# The pre-cut check was `git diff origin/main -- docs/DECISIONS.md | grep -c '^-Executable'` being zero, and entry 550 is the
# first bundle that must change a published line on purpose, so the count would have had to be loosened to 2 - which stops
# catching anything, because two today becomes two plus a stray next week. This row asserts the exact corrections instead: every
# removed line must be one this file records, and every recorded correction must appear as removed (docs/DECISIONS.md entry 550).
set -u
cd "$(dirname "$0")/.."
doc=docs/DECISIONS.md
record=scripts/entry-tree-corrections.txt
failures=0
fail() { echo "entry tree corrections: FAILED: $1"; failures=$((failures + 1)); }
removed=$(git diff origin/main -- "$doc" | sed -n 's/^-Executable tree: `\([^`]*\)`.*/\1/p')
for value in $removed; do
  if ! grep -q "^$value->" "$record"; then
    fail "the diff removes the tree line '$value', which $record does not record as a correction"
  fi
done
while IFS= read -r line; do
  case "$line" in ''|'#'*) continue ;; esac
  old=${line%%->*}
  new=${line##*->}
  # A shell `case` rather than a pipe into grep: the reader can exit early and the writer dies of SIGPIPE, which is exactly what
  # the pipe-closure row checks for (entry 550).
  found=0
  for candidate in $removed; do
    [ "$candidate" = "$old" ] && found=1
  done
  if [ "$found" -ne 1 ]; then
    fail "the recorded correction $old->$new is not a line this diff removes, so the record and the file disagree"
  fi
  if ! grep -q "^Executable tree: \`$new\`" "$doc"; then
    fail "the recorded correction $old->$new says the line should now read $new, and no line does"
  fi
done < "$record"
if [ "$failures" -ne 0 ]; then
  echo "entry tree corrections: $failures failure(s)"
  exit 1
fi
echo "entry tree corrections: every removed tree line is a recorded correction, and every recorded correction is in the file"
