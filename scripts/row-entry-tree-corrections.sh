#!/bin/sh
# A corrected Executable tree line is a specific line, and the record of a correction has to outlive the diff that made it.
#
# The first version compared the record against `git diff origin/main`, which removes those lines exactly once: after the push the
# diff is empty and the row reds every run forever, which is a tripwire rather than a check (docs/DECISIONS.md entry 553). This
# version asserts the state the correction leaves behind, which is stable: for each recorded correction the old value must appear
# as no tree line in the current file, and the new value must appear as one.
set -u
cd "$(dirname "$0")/.."
doc=docs/DECISIONS.md
record=scripts/entry-tree-corrections.txt
failures=0
fail() { echo "entry tree corrections: FAILED: $1"; failures=$((failures + 1)); }
while IFS= read -r line; do
  case "$line" in ''|'#'*) continue ;; esac
  old=${line%%->*}
  new=${line##*->}
  if grep -q "^Executable tree: \`$old\`" "$doc"; then
    fail "the correction $old->$new is recorded, and a tree line still reads $old"
  fi
  if ! grep -q "^Executable tree: \`$new\`" "$doc"; then
    fail "the correction $old->$new is recorded, and no tree line reads $new"
  fi
done < "$record"
if [ "$failures" -ne 0 ]; then
  echo "entry tree corrections: $failures failure(s)"
  exit 1
fi
echo "entry tree corrections: every recorded correction has left no tree line reading the old value, and every new value is present"
