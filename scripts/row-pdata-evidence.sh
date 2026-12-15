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
case "$rejected" in
  *"windows-pdata: evidence: entry 0: it read codes [offset 2 op 0x2 info 0x0] from the slot words [0x0202 0x0203]"*)
    echo "pdata evidence: a rejected entry printed the code it read and the slot words behind it" ;;
  *) fail "a rejected entry printed no evidence line: $(printf '%s' "$rejected" | grep -c 'evidence' || true) evidence line(s)" ;;
esac
# A rejection with no code read at all still has to carry its evidence, so the line is not tied to one rule.
offset=$(run synthetic-pdata-bad-offset.exe)
case "$offset" in
  *"windows-pdata: evidence: entry 0: it read codes [] from the slot words [0x0230]"*)
    echo "pdata evidence: the position rule's rejection printed the slot word it read" ;;
  *) fail "the position rule's rejection printed no evidence line" ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "pdata evidence: both rejecting images carry the bytes they read"
