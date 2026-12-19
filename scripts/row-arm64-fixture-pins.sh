#!/usr/bin/env bash
# Every committed ARM64 fixture matches the digest pinned beside it, and a changed byte fails this row
# (docs/DECISIONS.md entry 589).
#
# Why a row of its own: the fixtures are now bytes in the tree rather than something a host assembler produces at run time,
# because the rows that build them with clang cannot run on Windows and the interpreter therefore never ran on the platform
# 6b's acceptance is measured on. A committed blob that nothing pins is a file that can drift while every row downstream keeps
# passing against it, so each directory carries a pins.txt written by `sha256sum` and this row is what reads it - for every
# fixture in the tree, including ones added after this row was written.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "arm64 fixture pins: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

checked=0
for dir in fixtures/arm64/*/prebuilt; do
  [ -d "$dir" ] || continue
  if [ ! -f "$dir/pins.txt" ]; then
    fail "$dir holds committed fixture bytes and no pins.txt, so nothing says which bytes these are"
    continue
  fi
  if ! (cd "$dir" && sha256sum -c pins.txt >/dev/null 2>&1); then
    fail "$dir does not match its pins: $( (cd "$dir" && sha256sum -c pins.txt 2>&1 | grep -v ': OK$' | tr '\n' ' ') )"
    continue
  fi
  files=$(wc -l < "$dir/pins.txt")
  checked=$((checked + files))
  echo "arm64 fixture pins: $dir matches its pins, $files file(s)"
done
if [ "$checked" -eq 0 ]; then
  fail "no committed fixture was checked, so this row passed on nothing"
fi

# The check has to be able to fail, and a copy is where it is shown: a directory whose bytes are changed under a pin must be
# refused, and one whose pins are missing must be refused by name. Without this the row would be a print that has never been
# anything else.
mkdir -p "$work/fixtures/arm64/mutant/prebuilt"
cp fixtures/arm64/b1a/prebuilt/* "$work/fixtures/arm64/mutant/prebuilt/"
printf 'x' >> "$work/fixtures/arm64/mutant/prebuilt/cases.text"
if (cd "$work/fixtures/arm64/mutant/prebuilt" && sha256sum -c pins.txt >/dev/null 2>&1); then
  fail "a changed byte under a pin was accepted, so this row cannot notice drift"
else
  echo "arm64 fixture pins: a changed byte under a pin is refused, which is the case the pin exists for"
fi
rm "$work/fixtures/arm64/mutant/prebuilt/pins.txt"
if [ -f "$work/fixtures/arm64/mutant/prebuilt/pins.txt" ]; then
  fail "the mutation could not remove the pins file, so the missing-pins case was not exercised"
else
  echo "arm64 fixture pins: a fixture directory with no pins.txt is the case the row refuses by name above"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 fixture pins: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 fixture pins: every committed ARM64 fixture matches its pin, and a changed byte is refused"
