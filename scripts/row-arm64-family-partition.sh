#!/usr/bin/env bash
# A family's figure is a sum over its encodings, and a sum counts words only when the encodings tile the family
# (docs/DECISIONS.md entry 932).
#
# Why this row exists: entry 931's first family figure was 13,658 because the mask never pinned sf, op and S, so every word
# was counted once per combination; 932's carry family read 130 in one pass and 65 in another because one pass counted
# occurrences and the other counted distinct values. Both are the same defect - a number that no second tool reproduces -
# and both were caught by a person noticing, not by a row. So the partition is asserted here: each family's encodings must
# sum to the union of what they cover, counted in one named unit, and no word may sit in two encodings.
#
# The row is only worth having if it fails when the partition does, so it runs the checker against a copy whose mask has sf
# dropped and requires it to refuse that copy.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "family partition: FAILED: $1"; failures=$((failures + 1)); }

# The object is resolved the way the coverage row resolves it, so the same three states are told apart: a path, an
# environment that cannot fetch (3), and bytes that are not the pinned object (anything else).
if [ -n "${1:-}" ]; then
  obj=$1
elif [ -n "${LUANTI_OBJECT:-}" ]; then
  obj=$LUANTI_OBJECT
else
  fetch_rc=0
  obj=$(bash scripts/arm64-object.sh) || fetch_rc=$?
  case "$fetch_rc" in
    0) ;;
    3) echo "family partition: skipped: the object could not be fetched, so nothing was measured"
       exit 0 ;;
    *) echo "family partition: FAILED: the object fetch exited $fetch_rc, which is not an environment (3) - bytes came back that are not the pinned object"
       exit 1 ;;
  esac
fi
if [ ! -f "$obj" ]; then
  echo "family partition: skipped: $obj is not on this host, so nothing was measured"
  exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if python3 scripts/arm64-family-partition.py "$obj" > "$work/partition.txt" 2>&1; then
  grep -E ': mask ' "$work/partition.txt" || fail "the checker passed but printed no family line"
else
  cat "$work/partition.txt"
  fail "a family in the table does not tile the object's words, so its figure is not a count"
fi
for family in extended_register carry load_store_unsigned pair; do
  line=$(grep -E "^$family: mask " "$work/partition.txt" || true)
  if [ -z "$line" ]; then
    fail "$family printed no line, so its partition was not measured"
    continue
  fi
  echo "family partition: $line"
done
# The landed figure 931 quotes must still be the one this checker produces: 6,309 occurrences for the extended-register
# family, and the carry family's own count printed beside it. A figure that drifts here is a figure the entry no longer
# carries, which is the drift this row is for.
if ! grep -qE '^extended_register: mask ff200000, 8 encoding\(s\), 6309 occurrence' "$work/partition.txt"; then
  fail "the extended-register family no longer reads 6,309 occurrences, and entry 931 quotes that figure"
fi

# The two families this cut measured, held to the figures entry 933 quotes. The load/store class is 764,428 occurrences over
# 83,017 distinct values and the pair class 156,922 over 19,007, and each of them tiles its own encodings: the sum equals
# the union, which is the check that says the figure is a count of words rather than of encodings times words.
if ! grep -qE '^load_store_unsigned: mask ffc00000, 32 encoding\(s\), 764428 occurrence' "$work/partition.txt"; then
  fail "the load/store unsigned-offset family no longer reads 764,428 occurrences, and entry 933 quotes that figure"
fi
if ! grep -qE '^pair: mask ffc00000, 64 encoding\(s\), 156922 occurrence' "$work/partition.txt"; then
  fail "the pair family no longer reads 156,922 occurrences, and entry 933 quotes that figure"
fi
# Every row that claims a word in either family has the family's own mask. This is the check entry 933's third mask defect
# asked for: the row's mask and the family's mask are the same question asked twice, and the cut that left bit 24 out of
# the pair mask counted 10,450 words where the family holds 28,035 of them in the encodings it repairs.
if ! python3 - "$work/row-masks.txt" <<'ROWMASK'
import re, sys
mask_family = 0xFFC0_0000
values = set()
for size in (0, 1, 2, 3):
    for v in (0, 1):
        for opc in (0, 1, 2, 3):
            values.add(0x3900_0000 | (size << 30) | (v << 26) | (opc << 22))
for opc in (0, 1, 2, 3):
    for v in (0, 1):
        for mode in (0, 1, 2, 3):
            for l in (0, 1):
                values.add(0x2800_0000 | (opc << 30) | (v << 26) | (mode << 23) | (l << 22))
source = open("crates/arm64/src/block.rs", encoding="utf-8").read()
i = source.index("pub const COVERED")
j = source.index("];", i)
bad = []
for name, mask, value in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),', source[i:j]):
    m, w = int(mask.replace("_", ""), 16), int(value.replace("_", ""), 16)
    if (w & mask_family) in values and m != mask_family:
        bad.append("%s mask %08x" % (name, m))
open(sys.argv[1], "w", encoding="utf-8").write("\n".join(bad))
raise SystemExit(1 if bad else 0)
ROWMASK
then
  fail "these rows claim a word in the load/store or pair family and do not carry the family's mask: $(tr '\n' ' ' < "$work/row-masks.txt")"
else
  echo "family partition: every row in the load/store and pair families carries the family mask ffc00000"
fi

# Two mutations, because the checker has two ways to fail and each has happened: a sum compared against a set of values
# rather than against occurrences (932's own 130-against-65), and a mask that does not pin a field its encodings differ in,
# so two encodings take the same words (931's 13,658). A mutation the checker cannot see is not a mutation.
mutate() {
  python3 - "$1" "$2" <<'MUT'
import io, sys
source, kind = sys.argv[1], sys.argv[2]
text = io.open("scripts/arm64-family-partition.py", encoding="utf-8").read()
if kind == "unit":
    # The union counted as distinct values instead of occurrences: the sum of occurrences can no longer equal it.
    text = text.replace("union = sum(1 for w in words if (w & mask) in family)", "union = len(owner)")
    assert "union = len(owner)" in text
elif kind == "overlap":
    # The naive matcher: compare the masked word against the masked value, and drop sf from the carry mask, so the sf=0 and
    # sf=1 encodings both take the same words.
    text = text.replace("if (w & mask) == value]", "if (w & mask) == (value & mask)]")
    text = text.replace("0xFFE0_0000", "0x7FE0_0000")
    assert "(value & mask)" in text and "0x7FE0_0000" in text
else:
    raise SystemExit("unknown mutation " + kind)
io.open(source, "w", encoding="utf-8").write(text)
MUT
}
for mutation in unit overlap; do
  cp scripts/arm64-family-partition.py "$work/$mutation.py"
  if ! mutate "$work/$mutation.py" "$mutation"; then
    fail "the $mutation mutation could not be built, so that check was never exercised"
    continue
  fi
  if python3 "$work/$mutation.py" "$obj" --family carry > "$work/$mutation.txt" 2>&1; then
    cat "$work/$mutation.txt"
    fail "the checker passed the $mutation mutation, so that defect would reach an entry unnoticed"
  else
    case "$mutation" in
      unit) wanted='sum to' ;;
      overlap) wanted='sit in more than one encoding' ;;
    esac
    if grep -q "$wanted" "$work/$mutation.txt"; then
      echo "family partition: the $mutation mutation was refused: $(grep -m1 "$wanted" "$work/$mutation.txt")"
    else
      cat "$work/$mutation.txt"
      fail "the checker refused the $mutation mutation for some other reason, so that check is not what failed"
    fi
  fi
done

if [ "$failures" -ne 0 ]; then
  echo "family partition: $failures failure(s)"
  exit 1
fi
echo "family partition: both families tile their encodings, and an overlapping mask is refused"
