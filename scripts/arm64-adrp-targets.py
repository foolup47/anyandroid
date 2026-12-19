#!/usr/bin/env python3
"""Where the adrp instructions in a range of an AArch64 object point, by section.

Why this decodes the words itself instead of parsing a disassembler's text: the row that uses this first parsed
`llvm-objdump` output, and a verifier's stand-in that printed a real decode in a different format (`#0x4a0000` where
llvm-objdump prints `0x4a0000`) made the parse find nothing, the row print "0 adrp target(s)" and "no target lands in a
writable section" - which is true of an empty list - and exit 0 (docs/DECISIONS.md entry 622). Reading the section bytes
and decoding the one encoding this asks about removes both the format dependence and the versioned binary: the row runs
wherever python3 does.

The adrp encoding is `1 immlo(2) 10000 immhi(19) Rd(5)`; the target is the page of the pc plus the sign-extended
immediate shifted left twelve.

usage: arm64-adrp-targets.py <object> <start> <stop> [--empty] [--probe-address 0xADDR]
Prints one line per section with a count, then the total. Exits 1 when a target lands in a writable section.
"""
import struct
import sys

SHF_WRITE = 0x1


def sections(data):
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for i in range(e_shnum):
        base = e_shoff + i * e_shentsize
        (name, kind, flags, addr, off, size, link, info, align, entsize) = struct.unpack_from(
            "<IIQQQQIIQQ", data, base
        )
        out.append({"name": name, "type": kind, "flags": flags, "addr": addr, "off": off, "size": size})
    names = out[e_shstrndx]
    for s in out:
        raw = data[names["off"] + s["name"]:]
        s["name"] = raw[: raw.index(b"\0")].decode()
    return out


def sext(value, bits):
    if value & (1 << (bits - 1)):
        return value - (1 << bits)
    return value


def main(argv):
    path, start, stop = argv[1], int(argv[2], 16), int(argv[3], 16)
    empty = "--empty" in argv
    probe = None
    if "--probe-address" in argv:
        probe = int(argv[argv.index("--probe-address") + 1], 16)
    data = open(path, "rb").read()
    secs = sections(data)
    text = [s for s in secs if s["name"] == ".text"][0]
    base = text["off"] + (start - text["addr"])
    targets = []
    if not empty:
        for at in range(start, stop, 4):
            word, = struct.unpack_from("<I", data, base + (at - start))
            if word & 0x9F000000 != 0x90000000:
                continue
            immlo = (word >> 29) & 0x3
            immhi = (word >> 5) & 0x7FFFF
            imm = sext((immhi << 2) | immlo, 21) << 12
            targets.append(((at & ~0xFFF) + imm) & 0xFFFFFFFFFFFFFFFF)
    if probe is not None:
        targets.append(probe)
    counts = {}
    writable = []
    for t in targets:
        name = None
        for s in secs:
            if s["size"] and s["addr"] <= t < s["addr"] + s["size"]:
                name = s["name"]
                if s["flags"] & SHF_WRITE:
                    writable.append((t, name))
                break
        key = name if name else "no section"
        counts[key] = counts.get(key, 0) + 1
    print("arm64 adrp: %d adrp target(s) classified against %d section(s)" % (len(targets), len(secs)))
    for name in sorted(counts):
        print("arm64 adrp:   %-16s %d" % (name, counts[name]))
    for t, name in writable:
        print("arm64 adrp: FAILED: a target at 0x%x lands in %s, which is writable" % (t, name))
    if writable:
        return 1
    print("arm64 adrp: no target lands in a writable section")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
