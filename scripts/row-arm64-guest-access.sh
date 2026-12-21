#!/bin/bash
# Is every guest memory access computed by the one function that bounds-checks it?
#
# Why this exists: the translator's blocks reach guest memory by adding the guest base to an address the arm computed, and
# until 679 nothing checked that address against the length of the region - a guest store past its allocation wrote into
# the host heap, and a pointer far past the base or below it passed through the same way (docs/DECISIONS.md entries 677 and
# 678). The fix is one function that computes the effective address, bounds-checks the size it is about to move, and then
# performs the access, with no arm getting the base any other way.
#
# A rule like that is only as good as its coverage, and the coverage is countable: every guest access in `block.rs` is
# preceded by the line that turns a guest address into a host address, so this row counts those and requires the count to
# be zero. It is a progress meter as well as a guard - run while the conversion is in progress it prints how many sites are
# left and names the first few - and it is the difference between "all of them were converted" and "the ones I remembered
# were converted".
#
# usage: scripts/row-arm64-guest-access.sh [file]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
file=${1:-crates/arm64/src/block.rs}
# The marker is the comment the arms carry where they add the guest base to the address they computed. Counting the marker
# rather than the emit calls is deliberate: most `emit::load`/`emit::store` calls in this file move context fields, not
# guest memory, and counting those would report a number that has nothing to do with what this row is about.
left=$(grep -c "guest address -> host address" "$file" || true)
if [ "$left" -ne 0 ]; then
  echo "guest access: FAILED: $left site(s) in $file still add the guest base by hand, so nothing bounds-checks them:"
  grep -n "guest address -> host address" "$file" | head -8 | sed 's/^/  /'
  exit 1
fi
echo "guest access: no site in $file adds the guest base by hand, so every guest access goes through the one function that bounds-checks it"
