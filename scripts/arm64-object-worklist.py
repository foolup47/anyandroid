#!/usr/bin/env python3
"""Order the translation worklist by the pinned object rather than by the size of the refusal list.

Why this exists: on 2027-01-01 the worklist was ordered by how many cases a family refused, and the two cuts that did
were spent on the SIMD saturating family, which turned out to be worth six words in the pinned object. The measure was a
count of cases in a corpus written by hand; the object is what real code executes. This row is that ordering, re-runnable
when the object, the COVERED table or the refused list changes, so a reader can check the order rather than believe it
(docs/DECISIONS.md entry 921).

What it does: takes the object's own words (scripts/arm64-object-words.py), the COVERED table from
crates/arm64/src/block.rs, and a list of refused words (one `fixture offset word` per line, which the pair row's log
carries). Each refused word is reduced to its form with the register fields free - Rd 0-4, Rn 5-9, Rm 16-20 - and the
object's words matching that form are counted. A word only counts when no COVERED row claims it, so a form whose
representative is refused but whose common encoding is already translated does not get credit for words that work.

What it does not do: the form mask frees the register fields and nothing else, so a form whose immediate bits matter is
counted high. The count is a ranking instrument, not a coverage figure; object coverage is the other row's number.

usage: arm64-object-worklist.py <object> [refused-list] [--top N]
"""
import collections
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BLOCK = os.path.join(ROOT, "crates/arm64/src/block.rs")
WORDS = os.path.join(ROOT, "scripts/arm64-object-words.py")
FORM = 0xFFE0_FC00  # Rd 0-4, Rn 5-9 and Rm 16-20 free
# A family is the opcode and the operand size with every field of the encoding free, which is what makes its figure a
# measurement of the object rather than a lower bound: a form frees the registers and pins the immediate, so a family the
# corpus represents with one encoding is counted at that encoding's share, while a family mask counts every word of the
# family whatever encoding it uses (docs/DECISIONS.md entry 922). Each entry is (name, mask, value) and the mask pins the
# bits that make it that family: sf, the opcode field, and the bit that separates an immediate operand from a register one.
FAMILIES = [
    # sf = 0, opcode 01011, bit 21 = 0: add/sub shifted-register at 32 bits, both opcodes, both flag settings, all four
    # shift types and all 64 shift amounts. `neg w` is this family with Rn = 31 and op = 1.
    ("shifted-register add/sub 32-bit (with neg)", 0x9F20_0000, 0x0B00_0000),
    # sf = 1, opcode 11011, bits 23:21 = 000, bit 15 free: madd and msub at 64 bits, which is the pair the multiply-add
    # and multiply-subtract rows translate. Bits 23:21 are in the mask and not just bit 15, because the same opcode with
    # 23:21 = 010 is smulh and 001 is smaddl - a mask that freed those bits would count the long-multiply forms as this
    # family, and the object does carry them (docs/DECISIONS.md entry 922).
    ("multiply-add/subtract 64-bit (madd, msub)", 0x9FE0_0000, 0x9B00_0000),
]


def covered():
    """The table, grouped by mask: {mask: {value: name}}."""
    src = open(BLOCK, encoding="utf-8").read()
    i = src.index("pub const COVERED")
    j = src.index("];", i)
    rows = re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*[^)]*\)', src[i:j])
    by_mask = collections.defaultdict(dict)
    for name, mask, value in rows:
        by_mask[int(mask, 16)][int(value, 16)] = name
    return by_mask


def object_words(path):
    out = subprocess.run([sys.executable, WORDS, path], capture_output=True, text=True, check=True).stdout
    words = []
    for line in out.splitlines():
        w, n = line.split()
        words.append((int(w, 16), int(n)))
    return words


def refused_words(path):
    """(form key, representative word) per line of `fixture offset word`."""
    forms = collections.OrderedDict()
    for line in open(path, encoding="utf-8"):
        parts = line.split()
        if len(parts) < 3 or not parts[2].startswith("0x"):
            continue
        word = int(parts[2], 16)
        forms.setdefault(word & FORM, word)
    return forms


def main() -> int:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    top = 15
    for a in sys.argv[1:]:
        if a.startswith("--top"):
            top = int(sys.argv[sys.argv.index(a) + 1])
    if not args:
        raise SystemExit("usage: arm64-object-worklist.py <object> [refused-list] [--top N]")
    obj_path = args[0]
    if not os.path.exists(obj_path):
        print("object worklist: skipped, there is no object at %s on this host" % obj_path)
        return 0
    masks = list(covered().items())
    words = object_words(obj_path)
    total = sum(n for _, n in words)
    unclaimed = 0
    per_form = collections.Counter()
    per_family = collections.Counter()
    family_total = collections.Counter()
    forms = refused_words(args[1]) if len(args) > 1 else {}
    for word, count in words:
        claimed = False
        for mask, values in masks:
            if (word & mask) in values:
                claimed = True
                break
        for name, mask, value in FAMILIES:
            if word & mask == value:
                family_total[name] += count
                if not claimed:
                    per_family[name] += count
                break
        if not claimed:
            unclaimed += 1 * count
            key = word & FORM
            if key in forms:
                per_form[key] += count
    print("object worklist: %d word(s) in the object, %d claimed by no COVERED row (%.1f%%), %d form(s) refused by the corpus"
          % (total, unclaimed, 100.0 * unclaimed / total, len(forms)))
    if not forms:
        print("object worklist: no refused list was given, so there is no ordering to print - pass the pair row's refused lines")
        return 0
    rows = sorted(per_form.items(), key=lambda kv: -kv[1])
    covered_by_refusals = sum(n for _, n in rows)
    for key, n in rows[:top]:
        print("object worklist: %7d word(s)  form 0x%08x  e.g. 0x%08x" % (n, key, forms[key]))
    print("object worklist: the refused forms account for %d of the %d unclaimed word(s), %.1f%% of the gap and %.2f%% of the object"
          % (covered_by_refusals, unclaimed, 100.0 * covered_by_refusals / unclaimed, 100.0 * covered_by_refusals / total))
    print("object worklist: the other %d word(s) are forms no case names, which no refusal-list work reaches"
          % (unclaimed - covered_by_refusals))
    # Said in the output rather than only in the entry, because the number a reader takes away is the one printed here
    # (docs/DECISIONS.md entry 921): the corpus offers one representative per form, so a family it represents with one
    # encoding is counted at that encoding's share and every form figure above is a lower bound.
    print("object worklist: every form figure above is a lower bound - the form mask frees the register fields only, so a form "
          "the corpus represents with one encoding is counted at that encoding's share")
    # The families this cut is about, measured over the whole family rather than at the encodings the corpus happens to
    # name. This is the figure that says whether a family is worth a cut, and it is the figure the form table above cannot
    # give: the form the corpus offers is one encoding of the family, so the form's count is a floor on the family's share
    # while a family mask frees every field of the encoding and so counts the family exactly (docs/DECISIONS.md entry 922).
    for name, _mask, _value in FAMILIES:
        print("object worklist: family \"%s\": %d word(s) in the object, %d claimed by no COVERED row, %.2f%% of the object"
              % (name, family_total[name], per_family[name], 100.0 * family_total[name] / total))
    return 0


if __name__ == "__main__":
    sys.exit(main())
