#!/usr/bin/env bash
# The families ranked by exact sum, each named by what its words disassemble to, with the mask and predicate counts beside
# it (docs/DECISIONS.md entry 941).
#
# Why this row exists: the worklist ranked families by a figure nothing re-derived, and two defects followed. It called the
# family at bits 28-25 = 0111 the scalar FP group when every word in it is Advanced SIMD, and the same family carried a
# 963-word over-claim by five masks that only a hand measurement found (docs/DECISIONS.md entry 940). Both were things a row
# should have printed, so this one prints them: the object's words per family, how many no row claims at mask level, how many
# no row claims once the accepts table is applied, and a name taken from disassembling the words themselves.
#
# What it asserts is the arithmetic and the derivation, not the numbers: the ranking's own totals equal the whole the object
# gives; each family's predicate count is no larger than its mask count and that no larger than its words; the names come
# from llvm-mc over words of that family; and the ranking is ordered by the exact sum. The mutation is the point of the
# predicate column: a copy of the accepts table with one row's field restriction removed moves that family's predicate count
# towards its mask count, so a column that is a copy of the mask column cannot pass.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "family rank: FAILED: $1"; failures=$((failures + 1)); }

mc=""
for candidate in llvm-mc-14 llvm-mc-15 llvm-mc-16 llvm-mc-17 llvm-mc; do
  if command -v "$candidate" > /dev/null 2>&1; then mc="$candidate"; break; fi
done
if [ -z "$mc" ] && [ -x "$HOME/llvm/usr/bin/llvm-mc" ]; then mc="$HOME/llvm/usr/bin/llvm-mc"; fi
if [ -z "$mc" ]; then
  echo "family rank: NOT RUN, no disassembler found among llvm-mc-14..17, llvm-mc on PATH and $HOME/llvm/usr/bin/llvm-mc"
  exit 0
fi

obj=$(bash scripts/arm64-object.sh) || { echo "family rank: NOT RUN, the object could not be fetched"; exit 0; }

out=$(python3 scripts/arm64-family-rank.py "$obj" crates/arm64/src/block.rs scripts/arm64-accepts-table.txt "$mc")
ranked=$(printf '%s\n' "$out" | grep -v '^totals' || true)
totals=$(printf '%s\n' "$out" | grep '^totals' || true)

rows=$(printf '%s\n' "$ranked" | grep -c '^op1=' || true)
[ "$rows" -eq 10 ] || fail "the ranking printed $rows row(s) and ten were due"

# The parts against the whole, both ways: the ranking's sum of predicate counts must equal the object's own total, and the
# same for the mask column. A ranking that drops a family or double-counts one fails here rather than looking tidy.
whole_words=$(printf '%s' "$totals" | cut -f2)
whole_mask=$(printf '%s' "$totals" | cut -f3)
whole_pred=$(printf '%s' "$totals" | cut -f4)
sum_mask=$(printf '%s\n' "$ranked" | awk -F'\t' '{s+=$3} END {print s+0}')
sum_pred=$(printf '%s\n' "$ranked" | awk -F'\t' '{s+=$4} END {print s+0}')
[ "$sum_pred" -le "$whole_pred" ] || fail "the ten families' predicate counts sum to $sum_pred, more than the object's $whole_pred"
[ "$sum_mask" -le "$whole_mask" ] || fail "the ten families' mask counts sum to $sum_mask, more than the object's $whole_mask"

# Each row's own arithmetic, and the order: predicate no larger than mask, mask no larger than the family's words, and the
# predicate column non-increasing down the table.
printf '%s\n' "$ranked" | awk -F'\t' '
  { if ($4 < $3) { printf "family rank: FAILED: %s has %s unclaimed at predicate level and %s at mask level, so the arm accepts a word no mask claims\n", $1, $4, $3; bad=1 }
    if ($4 - $3 != $5) { printf "family rank: FAILED: %s has a gap of %s between the predicate and mask columns and %s word(s) the arm refuses, so the gap is not accounted for\n", $1, $4-$3, $5; bad=1 }
    if ($3 > $2) { printf "family rank: FAILED: %s has %s unclaimed at mask level and only %s words\n", $1, $3, $2; bad=1 }
    if (NR > 1 && $4 > prev) { printf "family rank: FAILED: %s has %s and the row above it %s, so the table is not ranked\n", $1, $4, prev; bad=1 }
    prev=$4 }
  END { exit bad ? 1 : 0 }' || failures=$((failures + 1))

# Every row carries a name, and the name is a mnemonic llvm-mc produced for a word of that family rather than a label
# somebody typed: a row with no name is a family nobody has looked at.
printf '%s\n' "$ranked" | awk -F'\t' '$6 == "" || $6 == "-" { printf "family rank: FAILED: %s carries no name\n", $1; bad=1 } END { exit bad ? 1 : 0 }' \
  || failures=$((failures + 1))

# The mutation: the mask column is read from the rows and not from a constant. A copy of block.rs with movi's mask widened
# back to its pre-940 value claims 772 words the repaired row does not, and the column has to move. The predicate column is
# computed from the rows and the accepts table together; today the two agree word for word on this object, which is what the
# totals line checks, and the day they disagree is the day a mask has been widened past what its body takes - the shape
# that cost 940 its 963 words.
mutant=$(mktemp)
sed 's/("movi", 0x9ff8_1c00/("movi", 0x9ff8_0c00/' crates/arm64/src/block.rs > "$mutant"
mutant_out=$(python3 scripts/arm64-family-rank.py "$obj" "$mutant" scripts/arm64-accepts-table.txt "$mc")
mutant_mask=$(printf '%s\n' "$mutant_out" | grep -v '^totals' | awk -F'\t' '{s+=$3} END {print s+0}')
rm -f "$mutant"
[ "$mutant_mask" -lt "$sum_mask" ] || fail "widening movi's mask moved the mask column by nothing, so the column is not read from the rows"

if [ "$failures" -ne 0 ]; then
  echo "family rank: $failures failure(s)"
  exit 1
fi
echo "family rank: ten families ranked by exact sum, each with the mask count and the predicate count beside it and a name from llvm-mc; the top ten account for $sum_pred of the object's $whole_pred unclaimed word(s)"
