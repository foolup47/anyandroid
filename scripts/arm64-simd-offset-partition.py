#!/usr/bin/env python3
"""The SIMD half of the register-offset class, counted by the encoding's own fields.

Why this exists: entry 939's partition was measured by hand, in a terminal, and typed into the entry - the form counts, the
size counts, the option counts and the Q share. Twenty hand-kept figures in one entry is the defect this record has spent
the day catching: a figure nothing re-derives is a figure that agrees with its tree on the day it is written and not after.
So the partition is printed by a row and the entry quotes the row (docs/DECISIONS.md entry 939).

The class: bits 29-27 = 111, bits 25-24 = 00, bit 21 = 1 and bits 11-10 = 10 - the register-offset class, whose integer
half is bit 26 = 0 and whose SIMD half is bit 26 = 1. Inside it, bits 31-30 are the size field, bits 23-22 the opc field,
bits 15-13 the option and bit 12 the S bit.

usage: arm64-simd-offset-partition.py <object>
prints one line per part, prefixed `simd-offset partition: `, and a totals line the row reconciles.
"""
import collections
import struct
import sys

SIZES = {0: "B", 1: "H", 2: "S", 3: "D"}
OPTIONS = {0b010: "UXTW", 0b011: "LSL", 0b110: "SXTW"}


def words_of(path):
    data = open(path, "rb").read()
    shoff = struct.unpack_from("<Q", data, 0x28)[0]
    shentsize = struct.unpack_from("<H", data, 0x3A)[0]
    shnum = struct.unpack_from("<H", data, 0x3C)[0]
    out = []
    for i in range(shnum):
        f = struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * shentsize)
        if not (f[2] & 0x4) or f[5] == 0:
            continue
        blob = data[f[4]:f[4] + f[5]]
        out.extend(struct.unpack_from("<%dI" % (len(blob) // 4), blob))
    return out


def in_class(w):
    return (w >> 27) & 0x7 == 0b111 and (w >> 24) & 0x3 == 0 and (w >> 21) & 1 == 1 and (w >> 10) & 0x3 == 0b10


def form(w):
    size = (w >> 30) & 0x3
    opc = (w >> 22) & 0x3
    if opc == 2:
        return "STR Q"
    if opc == 3:
        return "LDR Q"
    if opc == 0:
        return "STR " + SIZES[size]
    if opc == 1:
        return "LDR " + SIZES[size]
    return "opc %d" % opc


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip().split("\n")[-1], file=sys.stderr)
        return 2
    words = [w for w in words_of(argv[1]) if in_class(w)]
    simd = [w for w in words if (w >> 26) & 1]
    forms = collections.Counter(form(w) for w in simd)
    sizes = collections.Counter(SIZES[(w >> 30) & 0x3] for w in simd)
    options = collections.Counter(
        "%s S%d" % (OPTIONS.get((w >> 13) & 0x7, "option %d" % ((w >> 13) & 0x7)), (w >> 12) & 1) for w in simd)
    q = sum(1 for w in simd if ((w >> 22) & 0x3) in (2, 3))
    for name in sorted(forms):
        print("simd-offset partition: form %s %d" % (name, forms[name]))
    for name in sorted(sizes):
        print("simd-offset partition: size %s %d" % (name, sizes[name]))
    for name in sorted(options):
        print("simd-offset partition: option %s %d" % (name, options[name]))
    print("simd-offset partition: q %d" % q)
    # One line in a fixed order, because the figures block reads a fixed set of groups: the order is the order of the keys
    # entry 939 states, and it is written down here rather than inferred from the sorted lines above.
    print("simd-offset figures: %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d"
          % (len(words), len(simd),
             forms.get("STR B", 0), forms.get("LDR B", 0), forms.get("STR H", 0), forms.get("LDR H", 0),
             forms.get("STR S", 0), forms.get("LDR S", 0), forms.get("STR D", 0), forms.get("LDR D", 0),
             forms.get("STR Q", 0), forms.get("LDR Q", 0),
             sizes.get("B", 0), sizes.get("H", 0), sizes.get("S", 0), sizes.get("D", 0),
             options.get("LSL S0", 0), options.get("LSL S1", 0), options.get("UXTW S0", 0), options.get("UXTW S1", 0),
             options.get("SXTW S0", 0), options.get("SXTW S1", 0), q))
    print("simd-offset totals: %d\t%d\t%d\t%d\t%d"
          % (len(words), len(simd), sum(forms.values()), sum(sizes.values()), sum(options.values())))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
