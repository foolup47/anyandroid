#!/usr/bin/env python3
"""A case that is refused must be refused on the form its name claims.

`pair case_stur_s: refused a form at 0x94 on 0x1e270021` is a case that was enumerated, counted, and never compared: the
refusal was `fmov s1, w1`, a form the translator does not have, so the case tested nothing while every count stayed green.
The form a case claims is the longest prefix of its name, after `case_`, that is a `COVERED` row's name; the refusing word
has to match that row's mask and value (docs/DECISIONS.md entry 677).

A refusal this check cannot name is not a pass either, and until entry 880 it printed a note and left the row green with
203 of 203 refusals unnamed. It is counted now, and the count is a ratchet (entry 880). A count is still not a list: the
same number of refusals can be a different set of words, so `--fixture` and `--unnamed-out` write one line per unnamed
refusal - fixture, case, offset and word - and the row compares that set against the committed list
(docs/DECISIONS.md entry 916).

usage: arm64-case-refusal-form.py [--fixture NAME] [--unnamed-out PATH] < pair-output

`--unnamed-out` needs `--fixture`, because a line that cannot say which corpus it came from is a line two fixtures can
collide on. Without `--unnamed-out` the script counts as it always did and writes nothing.
"""
import re
import sys

src = open("crates/arm64/src/block.rs", encoding="utf-8").read()
i = src.index("pub const COVERED")
j = src.index("];", i)
rows = {
    n: (int(m.replace("_", ""), 16), int(v.replace("_", ""), 16))
    for n, m, v, _ in re.findall(
        r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j]
    )
}

fixture = None
unnamed_out = None
argv = sys.argv[1:]
while argv:
    arg = argv.pop(0)
    if arg == "--fixture" and argv:
        fixture = argv.pop(0)
    elif arg == "--unnamed-out" and argv:
        unnamed_out = argv.pop(0)
    else:
        sys.stderr.write("arm64 pair: %s is not an argument this check takes\n" % arg)
        sys.exit(2)
if unnamed_out and not fixture:
    sys.stderr.write("arm64 pair: --unnamed-out needs --fixture, so a line can say which corpus it came from\n")
    sys.exit(2)

bad = 0
named_agreed = 0
named_refused_form = 0
unnamed = 0
for line in sys.stdin:
    m = re.match(r"pair (case_[a-z0-9_]+): refused a form at 0x([0-9a-f]+) on 0x([0-9a-f]{8})", line)
    if not m:
        continue
    name, offset, word = m.group(1), m.group(2), int(m.group(3), 16)
    stem = name[len("case_"):]
    claim = None
    for cut in range(len(stem), 0, -1):
        # A claim has to end at a word boundary in the case's name and be long enough to mean something: without this,
        # `case_bitfield_shift` claims `b`, the branch row, because `b` is a prefix of it.
        if cut != len(stem) and stem[cut] != "_":
            continue
        if cut < 3:
            continue
        if stem[:cut] in rows:
            claim = stem[:cut]
            break
    if claim is None:
        # Counted rather than noted, and named rather than only counted. A refusal that cannot be named is not a pass: it
        # is a case nothing compared, and while this line only printed, the row was green with every refusal in the bucket
        # unnamed - 203 of 203 (docs/DECISIONS.md entry 880). The count is a ratchet, and the ratchet's members are written
        # down so a swap of one refusal for another cannot pass as the same number (docs/DECISIONS.md entry 916).
        unnamed += 1
        if unnamed_out:
            with open(unnamed_out, "a", encoding="utf-8") as out:
                out.write("%s\t%s\t0x%s\t0x%08x\n" % (fixture, name, offset, word))
        continue
    named_refused_form += 1
    mask, value = rows[claim]
    if word & mask != value:
        print(
            f"arm64 pair: FAILED: {name} was refused on 0x{word:08x}, which is not `{claim}` "
            f"(mask 0x{mask:08x}, value 0x{value:08x})"
        )
        bad += 1
named_agreed = named_refused_form - bad
print(
    f"arm64 pair: refusals checked against the form their case names {named_refused_form} "
    f"({named_agreed} on the claimed form, {bad} on another), and refusals this check cannot name at all {unnamed}"
)
sys.exit(1 if bad else 0)
