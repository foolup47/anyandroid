#!/usr/bin/env bash
# The tree hash a cut states, as a property of the commit rather than of a checkout (docs/DECISIONS.md entry 646).
#
# Why it changed: the recipe was `git ls-files -z | ... | xargs -0 sha256sum`, which hashes the bytes in the working
# tree. A Windows checkout rewrites line endings, so the same commit computed 416f8658686cf9ed there and
# ae6d33ab5d7d6a1d on Linux, and every "Executable tree" line in the record was a Linux-host statement while reading as a
# statement about the tree. This reads the committed bytes instead: `git ls-tree -r` prints each entry's mode, type, blob
# id and path, in git's own path order, so the value is the same wherever the repository is checked out and whatever the
# checkout does to line endings. docs/DECISIONS.md is left out because the file that carries the entry cannot certify the
# hash it states.
#
# usage: entry-tree-recipe.sh [<rev>]   -> "<hash> <file count>" for that commit, HEAD by default
set -euo pipefail
cd "$(dirname "$0")/.."
rev=${1:-HEAD}
listing=$(git ls-tree -r "$rev" | grep -v "$(printf '\t')docs/DECISIONS.md$" || true)
if [ -z "$listing" ]; then
  echo "entry-tree-recipe: FAILED: $rev lists no files, so there is nothing to hash" >&2
  exit 1
fi
count=$(printf '%s\n' "$listing" | grep -c .)
hash=$(printf '%s\n' "$listing" | sha256sum | cut -c1-16)
printf '%s %s\n' "$hash" "$count"
