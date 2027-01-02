#!/usr/bin/env bash
# Does the scalar floating-point group still partition the way entry 942 states it, and is every mnemonic paired with the
# word it belongs to?
#
# The defect: the first partition of this family was taken from one batch disassembly and paired each mnemonic with the next
# word in the output. A warning line slid every later pairing by one, so the counts belonged to the wrong words and the entry
# quoted fmul 63 and fsqrt absent where the object has 5,027 and 262. This row prints the partition and refuses to report at
# all when the line count and the word count disagree, which is the check the first pass did not have
# (docs/DECISIONS.md entry 942).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
obj=${ARM64_OBJECT:-$HOME/.cache/a5/libluanti-arm64-468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1.so}
if [ ! -f "$obj" ]; then
  echo "scalar-fp partition: NOT RUN: the object is not on this host, so no form was counted"
  exit 0
fi
mc=${LLVM_MC:-$HOME/llvm/usr/bin/llvm-mc}
[ -x "$mc" ] || mc=llvm-mc
failures=0
fail() { echo "scalar-fp partition: FAILED: $1"; failures=$((failures + 1)); }
out=$(python3 scripts/arm64-scalar-fp-partition.py "$obj" "$mc" 2>&1) || fail "the partition exited non-zero: $(printf '%s' "$out" | tail -1)"
words=$(printf '%s\n' "$out" | sed -n 's/^scalar-fp totals: \([0-9]*\)\t.*/\1/p')
sum=$(printf '%s\n' "$out" | sed -n 's/^scalar-fp totals: [0-9]*\t\([0-9]*\)$/\1/p')
forms=$(printf '%s\n' "$out" | sed -n 's/^scalar-fp figures: [0-9]* \([0-9]*\)$/\1/p')
[ -n "$words" ] && [ -n "$sum" ] && [ -n "$forms" ] || fail "the totals line did not parse, so nothing was reconciled"
[ "$sum" -eq "$words" ] || fail "the form counts sum to $sum and the family is $words word(s), so a mnemonic is paired with the wrong word"
counted=$(printf '%s\n' "$out" | grep -c '^scalar-fp partition: form ' || true)
[ "$counted" -eq "$forms" ] || fail "$forms distinct form(s) were reported and $counted form line(s) printed"
if [ "$failures" -ne 0 ]; then
  echo "scalar-fp partition: $failures failure(s)"
  exit 1
fi
top=$(printf '%s\n' "$out" | grep '^scalar-fp partition: form ' | awk '{print $5" "$4}' | sort -rn | head -3 | tr '\n' ',')
echo "scalar-fp partition: $words word(s) in $forms form(s), the form counts sum to the whole, and every mnemonic is paired with its own word; largest: $top"
