#!/bin/sh
# A corrected Executable tree line is a specific line, and the record of a correction has to outlive the diff that made it.
#
# The first version compared the record against `git diff origin/main`, which removes those lines exactly once: after the push the
# diff is empty and the row reds every run forever, which is a tripwire rather than a check (docs/DECISIONS.md entry 553). This
# version asserts the state the correction leaves behind, which is stable: for each recorded correction the old value must appear
# as no tree line in the current file, and the new value must appear as one.
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
doc=docs/DECISIONS.md
record=scripts/entry-tree-corrections.txt
failures=0
fail() { echo "entry tree corrections: FAILED: $1"; failures=$((failures + 1)); }
while IFS= read -r line; do
  case "$line" in ''|'#'*) continue ;; esac
  old=${line%%->*}
  new=${line##*->}
  # A pair may record the commit its value belongs to as `new@sha`; the document holds the value, not the commit
  # (docs/DECISIONS.md entry 647).
  new=${new%%@*}
  if grep -q "^Executable tree: \`$old\`" "$doc"; then
    fail "the correction $old->$new is recorded, and a tree line still reads $old"
  fi
  if ! grep -q "^Executable tree: \`$new\`" "$doc"; then
    fail "the correction $old->$new is recorded, and no tree line reads $new"
  fi
done < "$record"
# Every tree line a cut adds is checked, and which rule applies depends on where it is. A line inside the newest block is a
# new entry's, and it must name the tree this tree delivers. A line above the newest block is a correction to a pushed
# entry, and it must name a value the corrections file records - because a correction names the tree of the commit the entry
# belongs to, not this tree (docs/DECISIONS.md entry 643 and 644).
recipe=$(python3 scripts/entry-tree-recipe.py HEAD)
tree=$(printf '%s' "$recipe" | cut -d' ' -f1)
count=$(printf '%s' "$recipe" | cut -d' ' -f2)
newest=$(grep -n '^## [0-9][0-9]*\.' "$doc" | tail -1 | cut -d: -f1)
: > /tmp/.tree-corrections.out
# A HEAD~1 that is not there is not an empty diff: a shallow clone cannot answer this question, and a positive verdict about
# a diff it could not read is the shape this row exists to refuse (docs/DECISIONS.md entry 796).
if ! git rev-parse --verify -q HEAD~1 >/dev/null; then
  echo "entry tree corrections: FAILED: there is no HEAD~1 in this clone, so this row cannot see what this commit added and will not report on it" >&2
  exit 1
fi
git diff HEAD~1 -- "$doc" | awk '/^\+Executable tree: `/ { print substr($0, 2) }' | while IFS= read -r line; do
  stated=$(printf '%s' "$line" | sed -n 's/^Executable tree: `\([0-9a-f]*\)`.*/\1/p')
  [ -n "$stated" ] || continue
  if [ "$stated" = "$tree" ]; then
    # The hash and the count are one statement: a line that names this tree's hash and a different number of files is a
    # count left behind by a restamp, which is its own failure and not a wrong hash (docs/DECISIONS.md entry 646).
    stated_count=$(printf '%s' "$line" | sed -n 's/^Executable tree: `[0-9a-f]*` over \([0-9][0-9]*\) files.*/\1/p')
    if [ -n "$stated_count" ] && [ "$stated_count" != "$count" ]; then
      echo "entry tree corrections: FAILED: an added tree line names this tree ($tree) over $stated_count file(s), and this tree hashes $count: $(printf '%s' "$line" | cut -c1-80)" >> /tmp/.tree-corrections.out
    fi
    continue
  fi
  if grep -q -- "$stated" "$record"; then
    continue
  fi
  echo "entry tree corrections: FAILED: an added tree line names $stated, which is neither this tree ($tree) nor a value the corrections file records: $(printf '%s' "$line" | cut -c1-80)" >> /tmp/.tree-corrections.out
done
if [ -s /tmp/.tree-corrections.out ]; then
  cat /tmp/.tree-corrections.out
  failures=$((failures + 1))
fi
added=$(git diff HEAD~1 -- "$doc" | grep -c '^+Executable tree: `' || true)
rm -f /tmp/.tree-corrections.out
echo "entry tree corrections: $added added tree line(s), each naming this tree or a recorded correction, and this tree is $tree"
# A correction may not launder a value nothing computes: every recorded new value is checked against the tree of the commit
# recorded with it, so a pair whose new value is not a tree fails and names the pair (docs/DECISIONS.md entry 647).
if ! python3 scripts/entry-tree-correction-check.py "$record" "$doc"; then
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "entry tree corrections: $failures failure(s)"
  exit 1
fi
echo "entry tree corrections: every recorded correction has left no tree line reading the old value, and every new value is present"
