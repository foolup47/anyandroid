#!/usr/bin/env bash
# Does the SIMD half of the register-offset class still partition the way entry 939 says it does?
#
# The defect: the partition was measured by hand and typed into the entry - the form counts, the size counts, the option
# counts and the Q share - so nothing re-derived it and nothing would notice the day it stopped being true. This row prints
# it from the object's own bits and reconciles the parts against the whole (docs/DECISIONS.md entry 939).
#
# It can fail for the reason it names, and the proof is below rather than assumed: a copy of the counter that tallies the
# sizes over the whole class instead of the SIMD half reds the reconciliation with both numbers. A host without the object
# prints NOT RUN, because a partition certified on an object that is not there is the defect this row exists for.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
obj=${ARM64_OBJECT:-$HOME/.cache/a5/libluanti-arm64-468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1.so}
if [ ! -f "$obj" ]; then
  echo "simd-offset partition: NOT RUN: the object is not on this host, so no part of the partition was counted"
  exit 0
fi
out=$(python3 scripts/arm64-simd-offset-partition.py "$obj")
failures=0
fail() { echo "simd-offset partition: FAILED: $1"; failures=$((failures + 1)); }
class=$(printf '%s\n' "$out" | sed -n 's/^simd-offset totals: \([0-9]*\)\t.*/\1/p')
simd=$(printf '%s\n' "$out" | sed -n 's/^simd-offset totals: [0-9]*\t\([0-9]*\)\t.*/\1/p')
forms=$(printf '%s\n' "$out" | sed -n 's/^simd-offset totals: [0-9]*\t[0-9]*\t\([0-9]*\)\t.*/\1/p')
sizes=$(printf '%s\n' "$out" | sed -n 's/^simd-offset totals: [0-9]*\t[0-9]*\t[0-9]*\t\([0-9]*\)\t.*/\1/p')
options=$(printf '%s\n' "$out" | sed -n 's/^simd-offset totals: .*\t\([0-9]*\)$/\1/p')
[ -n "$class" ] && [ -n "$simd" ] && [ -n "$forms" ] && [ -n "$sizes" ] && [ -n "$options" ] \
  || fail "the totals line did not parse, so nothing was reconciled"
[ "$simd" -le "$class" ] || fail "the SIMD half is $simd word(s) of a class of $class"
[ "$forms" -eq "$simd" ] || fail "the form counts sum to $forms and the SIMD half is $simd, so a form was dropped or counted twice"
[ "$sizes" -eq "$simd" ] || fail "the size counts sum to $sizes and the SIMD half is $simd"
[ "$options" -eq "$simd" ] || fail "the option counts sum to $options and the SIMD half is $simd"
q=$(printf '%s\n' "$out" | sed -n 's/^simd-offset partition: q \([0-9]*\)$/\1/p')
strq=$(printf '%s\n' "$out" | sed -n 's/^simd-offset partition: form STR Q \([0-9]*\)$/\1/p')
ldrq=$(printf '%s\n' "$out" | sed -n 's/^simd-offset partition: form LDR Q \([0-9]*\)$/\1/p')
[ "$q" -eq $(( ${strq:-0} + ${ldrq:-0} )) ] || fail "the Q share is $q and the Q forms are ${strq:-0} + ${ldrq:-0}"

# The proof that the reconciliation can fail: the sizes tallied over the class rather than the SIMD half.
mutant=$(mktemp --suffix=.py)
sed 's/collections.Counter(SIZES\[(w >> 30) & 0x3\] for w in simd)/collections.Counter(SIZES[(w >> 30) \& 0x3] for w in words)/' \
  scripts/arm64-simd-offset-partition.py > "$mutant"
mutant_sizes=$(python3 "$mutant" "$obj" | sed -n 's/^simd-offset totals: [0-9]*\t[0-9]*\t[0-9]*\t\([0-9]*\)\t.*/\1/p')
rm -f "$mutant"
[ "${mutant_sizes:-0}" != "$simd" ] || fail "tallying the sizes over the whole class moved nothing, so the reconciliation is not read from the counts"

if [ "$failures" -ne 0 ]; then
  echo "simd-offset partition: $failures failure(s)"
  exit 1
fi
echo "simd-offset partition: $simd word(s) of the $class-word register-offset class, and the form, size and option counts each sum to the whole; the mutation moves the size column"
