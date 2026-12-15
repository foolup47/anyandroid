#!/bin/bash
# Does a rejected .pdata entry print the bytes it read?
#
# The evidence line existed and printed nothing on the run it was written for, because its list was cleared at the top of
# the next entry and printed only after the loop, so it survived exactly one entry. Nothing required the line, so the
# regression stayed green (docs/DECISIONS.md entry 448). This row runs the example against a synthetic image whose entry
# must be rejected and requires the evidence line to name both the code it read and the slot words behind it.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/pdata-evidence
mkdir -p "$out"
failures=0
fail() { echo "pdata evidence: FAILED: $1"; failures=$((failures + 1)); }
python3 scripts/make-pdata-image.py "$out" > /dev/null
run() { cargo run -q -p anyandroid-native --example windows_pdata -- "$out/$1" 2>&1 || true; }
rejected=$(run synthetic-pdata-bad-order.exe)
offset=$(run synthetic-pdata-bad-offset.exe)
# Fixed-string matching, not a case pattern: `[0x0202 0x0203]` unquoted is a glob character class that matches a single
# character, so a quoting edit would weaken this row silently (docs/DECISIONS.md entry 449).
printf '%s' "$rejected" > "$out/rejected.txt"
printf '%s' "$offset" > "$out/offset.txt"
if grep -qF 'windows-pdata: evidence: entry 0: 2 code(s), the array is [0x0202 0x0203], and it read codes [offset 2 op 0x2 info 0x0]' "$out/rejected.txt"; then
  echo "pdata evidence: a rejected entry printed its code count, its whole array and the codes it read"
else
  fail "a rejected entry printed no evidence line"
fi
# The evidence has to be above the failure it explains, or a reader meets the rule before the bytes.
evidence_line=$(grep -n 'windows-pdata: evidence:' "$out/rejected.txt" | head -1 | cut -d: -f1)
failure_line=$(grep -n 'windows-pdata: FAILED:' "$out/rejected.txt" | head -1 | cut -d: -f1)
if [ "$evidence_line" -lt "$failure_line" ]; then
  echo "pdata evidence: the evidence line comes before the failure it explains"
else
  fail "the evidence line does not come before the failure line"
fi
# A rejection with no code read at all still has to carry its evidence, so the line is not tied to one rule.
if grep -qF 'windows-pdata: evidence: entry 0: 1 code(s), the array is [0x0230], and it read codes []' "$out/offset.txt"; then
  echo "pdata evidence: the position rule's rejection printed the array it read"
else
  fail "the position rule's rejection printed no evidence line"
fi
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "pdata evidence: both rejecting images carry the bytes they read"
