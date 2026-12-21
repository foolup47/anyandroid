#!/usr/bin/env bash
# How much of a real object's code the translator covers, counted the way the arms decide rather than the way the masks
# admit (docs/DECISIONS.md entry 676).
#
# Why this exists: the first census of /tmp/libluanti-arm64.so counted a word as covered when any `COVERED` row's mask and
# value matched, and printed 2,085,058 of 3,130,128 words (66.613%). That is a mask union, not a coverage count: `lsr_imm`'s
# mask constrains only bits 31:23, so it admits every bitfield immediate, and `ldr_reg_x`'s leaves the option and S fields
# free, so it admits plain register-offset loads. Words a mask admits and its own arm refuses numbered 44,995, and the
# verifier's independent count on the pushed tree was 2,031,516 (64.902%). The figure an entry quotes has to be one the tree
# reproduces and one that cannot drift optimistic when a mask is loosened, so this row applies the same inner checks the
# arms make and prints the count, the percentage, and the rows that admit nothing in this object.
#
# usage: scripts/row-arm64-object-coverage.sh [object] [text-vaddr-hex] [text-size-hex]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
obj=${1:-/tmp/libluanti-arm64.so}
vaddr=${2:-0x626550}
size=${3:-0xbf0c40}
if [ ! -f "$obj" ]; then
  echo "object coverage: skipped: $obj is not on this host, so nothing was measured"
  exit 0
fi
python3 - "$obj" "$vaddr" "$size" <<'PY'
import re, struct, sys
obj, vaddr, size = sys.argv[1], int(sys.argv[2], 16), int(sys.argv[3], 16)
src = open('crates/arm64/src/block.rs', encoding='utf-8').read()
i = src.index('pub const COVERED'); j = src.index('];', i)
rows = [(n, int(m.replace('_', ''), 16), int(v.replace('_', ''), 16))
        for n, m, v, f in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j])]

def accepts(name, w):
    """The checks the arm makes after its mask matches, copied from block.rs. A row not listed here has none."""
    if name == 'lsr_imm':
        wide = w & 0x8000_0000 != 0
        immr, imms = (w >> 16) & 0x3f, (w >> 10) & 0x3f
        top = 63 if wide else 31
        return imms == top and immr <= top
    if name in ('add_reg', 'sub_reg', 'and_reg', 'orr_reg', 'eor_reg'):
        return ((w >> 22) & 3) == 0 and ((w >> 10) & 0x3f) == 0
    if name in ('ldr_reg', 'ldr_reg_x'):
        return ((w >> 12) & 3) in (0, 1, 3) and ((w >> 10) & 3) == 0
    if name == 'movi':
        return ((w >> 12) & 0xf) != 0xf        # cmode 1111 is the FP immediate, refused by vector_immediate
    return True

with open(obj, 'rb') as f:
    f.seek(vaddr); blob = f.read(size)
words = struct.unpack_from('<%dI' % (len(blob) // 4), blob)
covered = 0
per_row = [0] * len(rows)
for w in words:
    hit = False
    for k, (n, mask, val) in enumerate(rows):
        if w & mask == val & mask and accepts(n, w):
            per_row[k] += 1
            hit = True
    if hit:
        covered += 1
total = len(words)
print("object coverage: %d word(s) of %d covered, %.3f%%, counted with each row's own arm predicates (%d row(s))"
      % (covered, total, 100.0 * covered / total, len(rows)))
zero = [n for (n, _, _), c in zip(rows, per_row) if c == 0]
print("object coverage: %d row(s) admit no word in this object: %s" % (len(zero), ", ".join(zero)))

# The count has to be able to be wrong in both directions, so both are shown on words this script builds itself: a word
# that matches `lsr_imm`'s mask and is a different bitfield operation must be refused, and a real `lsr` must be accepted.
loose = 0xd340_7c00          # lsl x0, x0, #0: matches lsr_imm's mask, fails its imms test
real = 0xd348_fc29           # lsr x9, x1, #8
row = [r for r in rows if r[0] == 'lsr_imm'][0]
def matched(w, r): return w & r[1] == r[2] & r[1]
bad = 0
if not (matched(loose, row) and not accepts('lsr_imm', loose)):
    print("object coverage: FAILED: the lsr_imm predicate does not discriminate: it %s the lsl word"
          % ("accepted" if accepts('lsr_imm', loose) else "did not match"))
    bad += 1
if not (matched(real, row) and accepts('lsr_imm', real)):
    print("object coverage: FAILED: the lsr_imm predicate refuses a real lsr word")
    bad += 1
if bad:
    sys.exit(1)
print("object coverage: the predicate discriminates: it refuses 0x%08x (lsl) and accepts 0x%08x (lsr)" % (loose, real))
PY
