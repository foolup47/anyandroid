#!/usr/bin/env bash
# Every committed ARM64 fixture matches the digest pinned beside it, and the refusal is exercised rather than described
# (docs/DECISIONS.md entries 589 and 590).
#
# Why a row of its own: the fixtures are now bytes in the tree rather than something a host assembler produces at run time,
# because the rows that build them with clang skip on the platforms without one. A committed blob that nothing pins is a file
# that can drift while every row downstream keeps passing against it, so each directory carries a pins.txt written by
# `sha256sum` and this row reads it - for every fixture in the tree, including ones added after this row was written.
#
# The walk is a function over a root so the mutation can go through it. The first version described its missing-pins case in
# a sentence and never ran it, because the mutant lived outside the tree the walk covered: a row that says what it would do
# instead of doing it is the defect this project keeps closing (entry 590).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "arm64 fixture pins: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# walk <root>: check every <root>/arm64/*/prebuilt against its pins.txt. Sets walked_files and refused to the number and the
# names this pass refused, so the caller can require a refusal where one is due.
walk() {
  local root=$1 dir files
  walked_files=0
  refused=0
  for dir in "$root"/arm64/*/prebuilt; do
    [ -d "$dir" ] || continue
    if [ ! -f "$dir/pins.txt" ]; then
      echo "arm64 fixture pins: $dir holds committed fixture bytes and no pins.txt, so nothing says which bytes these are"
      refused=$((refused + 1))
      continue
    fi
    if ! (cd "$dir" && sha256sum -c pins.txt >/dev/null 2>&1); then
      echo "arm64 fixture pins: $dir does not match its pins: $( (cd "$dir" && sha256sum -c pins.txt 2>&1 | grep -v ': OK$' | tr '\n' ' ') )"
      refused=$((refused + 1))
      continue
    fi
    files=$(wc -l < "$dir/pins.txt")
    walked_files=$((walked_files + files))
    echo "arm64 fixture pins: $dir matches its pins, $files file(s)"
  done
}

walk fixtures
if [ "$refused" -ne 0 ]; then
  fail "a committed fixture directory in the tree does not match its pins"
fi
if [ "$walked_files" -eq 0 ]; then
  fail "no committed fixture was checked, so this row passed on nothing"
fi
tree_files=$walked_files

# The refusals, through the same walk, on copies: one with a byte appended under a pin, one with the pins removed.
mkdir -p "$work/mutants/arm64/changed/prebuilt" "$work/mutants/arm64/unpinned/prebuilt"
cp fixtures/arm64/b1a/prebuilt/* "$work/mutants/arm64/changed/prebuilt/"
cp fixtures/arm64/b1a/prebuilt/* "$work/mutants/arm64/unpinned/prebuilt/"
printf 'x' >> "$work/mutants/arm64/changed/prebuilt/cases.text"
rm "$work/mutants/arm64/unpinned/prebuilt/pins.txt"
walk "$work/mutants"
if [ "$refused" -ne 2 ]; then
  fail "the walk refused $refused of 2 mutant directories (a changed byte under a pin, and bytes with no pins), so a check it names is not a check it runs"
else
  echo "arm64 fixture pins: the walk refused both mutants - a changed byte under a pin, and bytes with no pins - so the two refusals this row is for are exercised, not described"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 fixture pins: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 fixture pins: $tree_files file(s) in the tree match their pins, and the walk refuses both kinds of drift"
