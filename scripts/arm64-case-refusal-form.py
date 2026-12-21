#!/usr/bin/env python3
"""A case that is refused must be refused on the form its name claims.

`pair case_stur_s: refused a form at 0x94 on 0x1e270021` is a case that was enumerated, counted, and never compared: the
refusal was `fmov s1, w1`, a form the translator does not have, so the case tested nothing while every count stayed green.
The form a case claims is the longest prefix of its name, after `case_`, that is a `COVERED` row's name; the refusing word
has to match that row's mask and value (docs/DECISIONS.md entry 677).

usage: arm64-case-refusal-form.py < pair-output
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

bad = 0
for line in sys.stdin:
    m = re.match(r"pair (case_[a-z0-9_]+): refused a form at 0x[0-9a-f]+ on 0x([0-9a-f]{8})", line)
    if not m:
        continue
    name, word = m.group(1), int(m.group(2), 16)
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
        print(f"arm64 pair: {name} claims no form a row names, so the refusal is not checked against a name")
        continue
    mask, value = rows[claim]
    if word & mask != value:
        print(
            f"arm64 pair: FAILED: {name} was refused on 0x{word:08x}, which is not `{claim}` "
            f"(mask 0x{mask:08x}, value 0x{value:08x})"
        )
        bad += 1
sys.exit(1 if bad else 0)
