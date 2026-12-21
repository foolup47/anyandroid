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
# The object is fetched rather than defaulted to a /tmp path (docs/DECISIONS.md entries 684 and 686), and the sections are
# read from the file itself, so the two ranges this row used to take on the command line are gone with the default.
if [ -n "${1:-}" ]; then
  obj=$1
elif [ -n "${LUANTI_OBJECT:-}" ]; then
  obj=$LUANTI_OBJECT
  if [ ! -f "$obj" ]; then
    echo "object coverage: skipped: LUANTI_OBJECT names $obj and it is not there, so nothing was measured"
    exit 0
  fi
else
  # The fetch's exit status decides between an environment and a defect: 3 is "the bytes never came" and skips, 1 is "the
  # bytes came and are not the pinned object" and reds. The first version turned both into a skip, so a changed pin read as
  # a runner without a network and only the gate's skipped count told them apart (docs/DECISIONS.md entry 688).
  fetch_rc=0
  obj=$(bash scripts/arm64-object.sh) || fetch_rc=$?
  case "$fetch_rc" in
    0) ;;
    3) echo "object coverage: skipped: the object could not be fetched, which is an environment; the fetch's own reason is above"
       exit 0 ;;
    *) echo "object coverage: FAILED: the object fetch exited $fetch_rc, which is not an environment (3) - bytes came back that are not the pinned object, so the pinned input changed under us; the fetch's own reason is above"
       exit 1 ;;
  esac
fi
if [ ! -f "$obj" ]; then
  echo "object coverage: skipped: $obj is not on this host, so nothing was measured"
  exit 0
fi
python3 - "$obj" <<'PY'
import re, struct, sys
obj = sys.argv[1]
# Every executable section, not a range somebody passed in: the figure used to cover `.text` and nothing else, and this
# object's `.plt` is 34,400 executable words the loader maps - which is where every sub-immediate in the object lives, so
# the instruction the table had no row for was outside the instrument that reports coverage (docs/DECISIONS.md entry 684).
def executable_sections(path):
    data = open(path, 'rb').read()
    shoff = struct.unpack_from('<Q', data, 0x28)[0]
    shentsize = struct.unpack_from('<H', data, 0x3a)[0]
    shnum = struct.unpack_from('<H', data, 0x3c)[0]
    shstrndx = struct.unpack_from('<H', data, 0x3e)[0]
    def header(index):
        return struct.unpack_from('<IIQQQQIIQQ', data, shoff + index * shentsize)
    names_at = header(shstrndx)[4]
    found = []
    for index in range(shnum):
        fields = header(index)
        flags, offset, size = fields[2], fields[4], fields[5]
        if not (flags & 0x4) or size == 0:
            continue
        start = names_at + fields[0]
        found.append((data[start:data.index(b'\0', start)].decode(), data[offset:offset + size]))
    return found
src = open('crates/arm64/src/block.rs', encoding='utf-8').read()
i = src.index('pub const COVERED'); j = src.index('];', i)
rows = [(n, int(m.replace('_', ''), 16), int(v.replace('_', ''), 16))
        for n, m, v, f in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j])]

def accepts(name, w):
    """The checks the arm makes after its mask matches, copied from block.rs. A row not listed here has none."""
    if name in ('add_reg', 'sub_reg', 'and_reg', 'orr_reg', 'eor_reg'):
        return ((w >> 22) & 3) == 0 and ((w >> 10) & 0x3f) == 0
    if name.startswith(('ldr_reg', 'str_reg')):
        # The sixteen register-offset rows pin their option and S, so the mask already decides this; the arm's own check
        # is the option set, which the rows enumerate (docs/DECISIONS.md entry 677).
        return ((w >> 13) & 7) in (0b011, 0b010)
    if name == 'movi':
        return ((w >> 12) & 0xf) != 0xf        # cmode 1111 is the FP immediate, refused by vector_immediate
    return True

words = []
sections = executable_sections(obj)
for name, blob in sections:
    words.extend(struct.unpack_from('<%dI' % (len(blob) // 4), blob))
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
print("object coverage: %d word(s) of %d covered, %.3f%%, counted with each row's own arm predicates (%d row(s)) over the executable sections %s"
      % (covered, total, 100.0 * covered / total, len(rows),
         ", ".join("%s %d" % (name, len(blob) // 4) for name, blob in sections)))
zero = [n for (n, _, _), c in zip(rows, per_row) if c == 0]
print("object coverage: %d row(s) admit no word in this object: %s" % (len(zero), ", ".join(zero)))

# The count has to be able to be wrong in both directions, so both are shown on words this script builds itself: a word
# that matches `movi`'s mask and is the FP immediate the arm refuses must be refused, and a real `movi` must be accepted.
# The `lsr_imm` pair this used to use no longer discriminates, because its row now pins N and imms and the mask alone
# refuses the lsl word - a control that cannot fail for the reason it names (docs/DECISIONS.md entry 677).
loose = 0x4f03_f600          # the cmode-1111 FP immediate: matches movi's mask, refused by its cmode test
real = 0x4f00_0400           # movi v0.4s, #0
row = [r for r in rows if r[0] == 'movi'][0]
def matched(w, r): return w & r[1] == r[2] & r[1]
bad = 0
if not (matched(loose, row) and not accepts('movi', loose)):
    print("object coverage: FAILED: the movi predicate does not discriminate: it %s the lsl word"
          % ("accepted" if accepts('lsr_imm', loose) else "did not match"))
    bad += 1
if not (matched(real, row) and accepts('movi', real)):
    print("object coverage: FAILED: the lsr_imm predicate refuses a real lsr word")
    bad += 1
if bad:
    sys.exit(1)
print("object coverage: the predicate discriminates: it refuses 0x%08x (the cmode-1111 immediate) and accepts 0x%08x (a movi)" % (loose, real))
PY
