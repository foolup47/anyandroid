#!/usr/bin/env bash
# The executable tree hash appears once in the record, on the newest entry's footer line.
#
# Why a row: entry 865's section 8 typed the executable tree hash into its body and it was the fourth wrong number in a
# section 8 across four versions of that entry, because the footer is stamped from the commit and a body copy is typed by a
# person. One place for the number is the footer, which the record gate already checks; a body that wants it has to say why
# rather than repeat it (docs/DECISIONS.md entry 865). This row is what makes that a rule and not a habit.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
hash=$(python3 scripts/entry-tree-recipe.py HEAD | awk '{print $1}')
[ -n "$hash" ] || { echo "entry tree once: the recipe printed no hash for HEAD"; exit 1; }
matches=$(grep -c -- "$hash" docs/DECISIONS.md || true)
if [ "$matches" != 1 ]; then
  echo "entry tree once: the executable tree $hash appears $matches time(s) in docs/DECISIONS.md, and it is allowed exactly once, on the newest entry's footer line"
  # Where it does appear, listed and nothing else: a bare `grep` in this position exits 1 when the hash appears nowhere, and
  # under pipefail the ERR trap then prints a second failure with a line number that names the reporting line rather than the
  # rule. The zero-occurrence case gets one reason (docs/DECISIONS.md entry 865).
  listed=$(grep -n -- "$hash" docs/DECISIONS.md || true)
  if [ -n "$listed" ]; then
    printf '%s\n' "$listed" | sed -n '1,5p'
  fi
  exit 1
fi
line=$(grep -n -- "$hash" docs/DECISIONS.md | cut -d: -f1)
text=$(sed -n "${line}p" docs/DECISIONS.md)
case "$text" in
  "Executable tree: \`$hash\`"*)
    ;;
  *)
    echo "entry tree once: the single occurrence of $hash is at line $line and is not an Executable tree: footer line"
    printf '%s\n' "$text"
    exit 1
    ;;
esac
# And it has to be the newest one: the footer of the last entry, not an older entry's footer that happens to carry it.
newest=$(grep -n '^Executable tree: `' docs/DECISIONS.md | tail -1 | cut -d: -f1)
if [ "$line" != "$newest" ]; then
  echo "entry tree once: $hash is on line $line and the newest footer line is $newest, so this is an older entry's tree"
  exit 1
fi
echo "entry tree once: the executable tree $hash appears once, on line $line, and that is the newest entry's footer line"
