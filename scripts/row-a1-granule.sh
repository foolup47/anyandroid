#!/usr/bin/env bash
# A1's mapping and protection half, measured on the real platform (docs/DECISIONS.md entry 304).
#
# The ELF expresses protections per 4 KB page and Windows changes them per 64 KB granule, so the row asserts what the
# loader asked the platform for and what the platform holds, on the same object, on whatever host runs it. It does not
# assert that the two agree - that is the defect this row exists to measure, and the line says which way it goes.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "a1 granule" "builds a shared object with the host cc and maps it into this process"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/loader-fixture.sh target/loader-fixture > /dev/null
obj=target/loader-fixture/liba1fixture.so
[ -f "$obj" ] || { echo "a1 granule: the fixture was not built"; exit 1; }

out=$(mktemp); trap 'rm -f "$out"' EXIT
cargo run -q -p anyandroid-loader --example granule -- "$obj" > "$out" 2>&1 || {
  echo "a1 granule: the loader did not map the fixture"; head -5 "$out"; exit 1; }

grep -qE '^granule: base 0x[0-9a-f]+, on the 64 KB granule, size 0x[0-9a-f]+, is a whole number of granules$' "$out" || {
  echo "a1 granule: the reservation is not on the granule, or its size is not a whole number of granules"; head -3 "$out"; exit 1; }
grep -qE '^granule: segment [0-9]+: first byte 0x[0-9a-f]{2} \(file 0x[0-9a-f]{2}\), last byte 0x[0-9a-f]{2} \(file 0x[0-9a-f]{2}\), zero-filled tail' "$out" || {
  echo "a1 granule: a segment's first or last byte is not what the file says"; head -5 "$out"; exit 1; }

# The bytes have to match the file, not merely be printed: a mismatch is the mapping being off by a page.
python3 - "$out" <<'PY'
import re, sys
text = open(sys.argv[1]).read()
bad = []
for m in re.finditer(r'first byte 0x([0-9a-f]{2}) \(file 0x([0-9a-f]{2})\), last byte 0x([0-9a-f]{2}) \(file 0x([0-9a-f]{2})\)', text):
    got_first, want_first, got_last, want_last = m.groups()
    if got_first != want_first or got_last != want_last:
        bad.append(m.group(0))
if bad:
    print("a1 granule: the mapped bytes differ from the file: " + "; ".join(bad))
    sys.exit(1)
PY

# The mismatch, printed rather than asserted: intent is the loader's bookkeeping, hardware is the platform's answer.
pages=$(grep -cE '^granule: segment [0-9]+: first page' "$out")
disagree=$(python3 - "$out" <<'COUNT'
import sys

want = {
    "ReadOnly": "r--p",
    "ExecuteRead": "r-xp",
    "ReadWrite": "rw-p",
    "ExecuteReadWrite": "rwxp",
    "NoAccess": "---p",
}
n = 0
for line in open(sys.argv[1]):
    if "first page" not in line or "intended Some(" not in line or 'hardware Some("' not in line:
        continue
    intended = line.split("intended Some(", 1)[1].split(")", 1)[0]
    hardware = line.split('hardware Some("', 1)[1].split('"', 1)[0]
    if want.get(intended) != hardware:
        n += 1
print(n)
COUNT
)
echo "a1 granule: $pages first-page reports, $disagree of them where the hardware protection is not the one the loader intended"
echo "a1 granule: the reservation is on the 64 KB granule, every segment's bytes are the file's, and the widening count is $(grep -oE '^granule: widenings [0-9]+' "$out" | awk '{print $3}')"
# A KNOWN RED PROBE, run by hand and deliberately not a row in scripts/gate.sh: the loader computes what each page should
# be and then protects whole 64 KB regions with the last answer, so on this host every page of the region is read-write-
# execute whatever the ELF asked. The row fails on that, and it stays out of the gate until the emulation is fixed
# (docs/DECISIONS.md entry 304).
if [ "$disagree" != 0 ]; then
  echo "a1 granule: $disagree page(s) where the hardware protection is not the one the ELF asked for"
  exit 1
fi
