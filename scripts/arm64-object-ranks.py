#!/usr/bin/env python3
"""The real object's ranking beside the corpus's: what libluanti.so is made of, family by family.

usage: arm64-object-ranks.py <objectform-file> <total-words>

`objectform-file` is what `pair_histogram --words <flat .text>` prints: `objectform 0x<word> <count>` for every distinct
encoding the builder refuses, with the total word count on the last line. The families are the same top-level opcode field
`arm64-set-cover.py` uses, so the two rankings are counted the same way (docs/DECISIONS.md entry 656). Mnemonics come from
`llvm-mc-14`, which is why the mnemonic table is limited to the encodings that carry the most instructions: the object has
hundreds of thousands of distinct encodings because every pc-relative immediate is its own word, and the tail of that list
is not worth a disassembler call.
"""
import collections
import subprocess
import sys

TRIPLE = "aarch64"
TOP = 2000


def family(word):
    value = int(word, 16)
    return "op1=%d op0=%s" % ((value >> 31) & 1, format((value >> 25) & 0xF, "04b"))


def mnemonics(words):
    """One llvm-mc call for the whole list: it disassembles a stream, so the answer comes back in order."""
    raw = []
    for w in words:
        value = int(w, 16)
        raw.append(" ".join("0x%02x" % ((value >> (8 * i)) & 0xFF) for i in range(4)))
    run = subprocess.run(
        ["llvm-mc-14", "--disassemble", "--triple=" + TRIPLE],
        input="\n".join(raw) + "\n", capture_output=True, text=True,
    )
    names = [l.strip() for l in run.stdout.split("\n") if l.strip() and not l.strip().startswith(".")]
    if len(names) != len(words):
        return None
    return [n.split()[0] for n in names]


def main():
    if len(sys.argv) < 3:
        print("usage: arm64-object-ranks.py <objectform-file> <total-words>", file=sys.stderr)
        return 2
    total = int(sys.argv[2])
    rows = []
    with open(sys.argv[1], encoding="utf-8") as handle:
        for line in handle:
            fields = line.split()
            if fields and fields[0] == "objectform":
                rows.append((fields[1], int(fields[2])))
    if not rows:
        print("arm64 object ranks: no objectform lines, so nothing was measured", file=sys.stderr)
        return 1
    refused = sum(c for _, c in rows)
    print("arm64 object ranks: %d word(s), %d refused (%.1f%%), %d distinct encoding(s)" % (
        total, refused, 100.0 * refused / total, len(rows)))
    fam = collections.Counter()
    for w, c in rows:
        fam[family(w)] += c
    for name, count in fam.most_common():
        print("arm64 object ranks: family %-14s %9d refused word(s), %5.2f%% of the object" % (
            name, count, 100.0 * count / total))
    top = rows[:TOP]
    names = mnemonics([w for w, _ in top])
    if names is None:
        print("arm64 object ranks: llvm-mc did not return one line per word, so no mnemonic table is printed")
        return 1
    by_mnemonic = collections.Counter()
    covered = 0
    for (w, c), name in zip(top, names):
        by_mnemonic[name] += c
        covered += c
    print("arm64 object ranks: the top %d encoding(s) carry %d of the %d refused word(s) (%.1f%%)" % (
        len(top), covered, refused, 100.0 * covered / refused))
    for name, count in by_mnemonic.most_common(15):
        print("arm64 object ranks: mnemonic %-10s %9d word(s), %5.2f%% of the object" % (
            name, count, 100.0 * count / total))
    return 0


if __name__ == "__main__":
    sys.exit(main())
