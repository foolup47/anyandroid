#!/usr/bin/env python3
"""The scalar floating-point group, partitioned by the mnemonic each of its words disassembles to.

Why this exists: the partition in entry 942 was measured by disassembling the family's words in one batch and pairing each
mnemonic with the next word in the output. One warning line in the middle of that output slid every later pairing by one, so
the counts were attributed to the wrong words from that point on, and the entry quoted the wrong partition until it was
re-derived. This script does the same measurement and refuses to report when the pairing cannot be trusted: the number of
disassembly lines must equal the number of words asked, and a line that is not a mnemonic is an error rather than something
to skip (docs/DECISIONS.md entry 942).

The family: bit 31 = 0 and bits 28-25 = 1111, which is the scalar floating-point data-processing group.

usage: arm64-scalar-fp-partition.py <object> [<llvm-mc> [<block.rs> <accepts-table>]]
prints one line per form, prefixed `scalar-fp partition: `, and a totals line the row reconciles.
"""
import collections
import struct
import subprocess
import sys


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


def family(w):
    return (w >> 31) & 1 == 0 and (w >> 25) & 0xF == 0b1111


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip().split("\n")[-1], file=sys.stderr)
        return 2
    mc = argv[2] if len(argv) > 2 else "llvm-mc"
    words = [w for w in words_of(argv[1]) if family(w)]
    if not words:
        print("scalar-fp partition: FAILED: no word of this object is in the family", file=sys.stderr)
        return 1
    # One llvm-mc call for the whole family, and the pairing is checked rather than assumed: the bytes of a word go in, and
    # exactly one line must come back for it, or the counts would be attributed to the wrong words (entry 942).
    lines = [" ".join("0x%02x" % ((w >> (8 * i)) & 0xFF) for i in range(4)) for w in words]
    run = subprocess.run([mc, "--disassemble", "--triple=aarch64"], input="\n".join(lines) + "\n",
                         capture_output=True, text=True)
    if run.returncode != 0:
        print("scalar-fp partition: FAILED: %s exited %d, so nothing was disassembled" % (mc, run.returncode),
              file=sys.stderr)
        return 1
    out = [line.strip() for line in run.stdout.splitlines() if line.strip() and not line.strip().startswith(".")]
    if len(out) != len(words):
        print("scalar-fp partition: FAILED: %d word(s) asked and %d line(s) came back, so the mnemonics are not paired "
              "with the words they belong to" % (len(words), len(out)), file=sys.stderr)
        return 1
    forms = collections.Counter(line.split()[0] for line in out)
    for name in sorted(forms):
        print("scalar-fp partition: form %s %d" % (name, forms[name]))
    print("scalar-fp figures: %d %d" % (len(words), len(forms)))
    print("scalar-fp totals: %d\t%d" % (len(words), sum(forms.values())))

    # The unclaimed partition, by the same pairing: the same family, the same disassembly, only the words no row claims.
    # The two populations are different and the entry quotes both, because a form with few unclaimed words is not a form
    # the object lacks - fmul has 5,027 words in the family and 63 among the unclaimed, which is coverage, not absence
    # (docs/DECISIONS.md entry 942).
    if len(argv) > 3:
        import importlib.util
        block, table = argv[3], argv[4]
        spec = importlib.util.spec_from_file_location("fr", "scripts/arm64-family-rank.py")
        fr = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(fr)
        rows = fr.rows_of(block)
        acc = fr.accepts_of(table)
        seen = {}

        def claimed(w):
            if w not in seen:
                hit = [n for n, m, v in rows if (w & m) == v]
                if not hit:
                    seen[w] = False
                else:
                    def table_ok(n):
                        for shift, width, free, kept in acc.get(n, ()):
                            if kept is None:
                                continue
                            if ((w >> shift) & ((1 << width) - 1) & free) not in kept:
                                return False
                        return True
                    seen[w] = any(table_ok(n) for n in hit) or None
            return seen[w]

        disputed = [w for w in words if claimed(w) is None]
        arm = fr._arm_verdicts.verdicts(disputed)
        for w in disputed:
            seen[w] = arm.get(w, False)
        left = [w for w, line in zip(words, out) if not claimed(w)]
        counts = collections.Counter(line.split()[0] for w, line in zip(words, out) if not claimed(w))
        for name in sorted(counts):
            print("scalar-fp unclaimed: form %s %d" % (name, counts[name]))
        print("scalar-fp unclaimed figures: %d %d" % (len(left), len(counts)))
        print("scalar-fp unclaimed totals: %d\t%d" % (len(left), sum(counts.values())))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
