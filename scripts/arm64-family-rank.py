#!/usr/bin/env python3
"""The families by exact sum, named by what their words disassemble to, with the two counts beside each.

Why this exists: the worklist ranked families by a figure nothing re-derived, and two things followed from that. It called
the family at bits 28-25 = 0111 the scalar FP group when every word in it is Advanced SIMD, and the same family carried a
963-word over-claim by five masks that only a hand measurement found (docs/DECISIONS.md entry 940). Both were things a row
should have printed, so this row prints them: for each family, the words the object has in it, how many no row claims at
mask level, and how many no row claims once the accepts table is applied - and a name, taken from disassembling the words
themselves rather than from a label somebody typed.

usage: arm64-family-rank.py <object> <block.rs> <accepts-table> [<llvm-mc>]
prints one line per family, largest predicate count first:
  <family> <object words> <mask unclaimed> <predicate unclaimed> <mask over-claims> <name>

The predicate column asks the arms about the words the table and the masks disagree on, so it is the arm's own decision;
the mask over-claims column is the part of the gap that the arm refuses, and the rest of the gap is the table refusing a
word the arm accepts - the two classes this instrument had been netting off (docs/DECISIONS.md entry 942).
"""
import collections
import importlib.util
import os
import re
import struct
import subprocess
import sys

_spec = importlib.util.spec_from_file_location(
    "arm64_arm_verdicts", os.path.join(os.path.dirname(os.path.abspath(__file__)), "arm64-arm-verdicts.py"))
_arm_verdicts = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_arm_verdicts)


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


def rows_of(path):
    src = open(path, encoding="utf-8").read()
    i = src.index("pub const COVERED")
    j = src.index("];", i)
    return [
        (n, int(m.replace("_", ""), 16), int(v.replace("_", ""), 16))
        for n, m, v, _f in re.findall(
            r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j]
        )
    ]


def accepts_of(path):
    table = collections.defaultdict(list)
    for line in open(path, encoding="utf-8"):
        if not line.strip() or line.startswith("#"):
            continue
        name, _field, shift, width, free, kept = line.rstrip("\n").split("\t")
        table[name].append(
            (int(shift), int(width), int(free, 16), None if kept == "all" else {int(v) for v in kept.split()})
        )
    return table


def main(argv):
    if len(argv) < 4:
        print(__doc__.strip().split("\n")[-2], file=sys.stderr)
        return 2
    obj, block, table_path = argv[1], argv[2], argv[3]
    mc = argv[4] if len(argv) > 4 else "llvm-mc-14"
    words = words_of(obj)
    rows = rows_of(block)
    table = accepts_of(table_path)

    def accepts(name, word):
        for shift, width, free, kept in table.get(name, ()):
            if kept is None:
                continue
            if ((word >> shift) & ((1 << width) - 1) & free) not in kept:
                return False
        return True

    seen = {}

    def claimed_mask(w):
        if ("m", w) not in seen:
            seen[("m", w)] = any((w & m) == v for _n, m, v in rows)
        return seen[("m", w)]

    def claimed_pred(w):
        if ("p", w) not in seen:
            seen[("p", w)] = any((w & m) == v and accepts(n, w) for n, m, v in rows)
        return seen[("p", w)]

    def family(w):
        return (w >> 31) & 1, (w >> 25) & 0xF

    # The words neither reading decides: a mask claims them and the table refuses them. Only the arm knows, so they are
    # asked in one batch and the predicate column follows the arm's answer (docs/DECISIONS.md entry 942). Without this the
    # predicate column can exceed the mask column, which is exactly what this row refused at the 942 tree: the table is
    # per-field, imms validity depends on immr, and it refused 0x927ff901 - `and x1, x8, #0xfffffffffffffffe` - which the
    # arm accepts and the mask claims.
    disputed = {w for w in words if claimed_mask(w) and not claimed_pred(w)}
    ARM = _arm_verdicts.verdicts(disputed)
    for w in disputed:
        seen.pop(("p", w), None)

    def claimed_pred(w):
        if ("p", w) not in seen:
            seen[("p", w)] = any((w & m) == v and accepts(n, w) for n, m, v in rows) or ARM.get(w, False)
        return seen[("p", w)]

    fams = collections.defaultdict(lambda: {"total": 0, "mask": 0, "pred": 0, "arm": 0, "words": []})
    for w in words:
        cell = fams[family(w)]
        cell["total"] += 1
        if not claimed_mask(w):
            cell["mask"] += 1
        if not claimed_pred(w):
            cell["pred"] += 1
            if claimed_mask(w):
                cell["arm"] += 1
            if len(cell["words"]) < 40:
                cell["words"].append(w)

    ranked = sorted(fams.items(), key=lambda kv: (-kv[1]["pred"], kv[0]))
    # One llvm-mc call for the words that need naming, so the name comes from the encoding rather than from a label.
    want = [(k, v) for k, v in ranked[:10] if v["words"]]
    raw = []
    slots = []
    for _k, v in want:
        for w in v["words"][:12]:
            raw.append(" ".join("0x%02x" % ((w >> (8 * i)) & 0xFF) for i in range(4)))
            slots.append(_k)
    names = []
    if raw:
        run = subprocess.run(
            [mc, "--disassemble", "--triple=aarch64"],
            input="\n".join(raw) + "\n",
            capture_output=True,
            text=True,
        )
        names = [
            line.strip()
            for line in run.stdout.split("\n")
            if line.strip() and not line.strip().startswith(".") and not line.strip().startswith('"')
        ]
    # The family's name is the mnemonic most of its sampled words disassemble to, not the first one: a family is a range
    # of the encoding and one word is not evidence about the rest of it (docs/DECISIONS.md entry 941).
    by_family = collections.defaultdict(collections.Counter)
    for k, line in zip(slots, names):
        if line:
            by_family[k][line.split()[0]] += 1
    name_by_family = {k: "/".join(m for m, _n in c.most_common(3)) for k, c in by_family.items()}
    for k, v in ranked[:10]:
        print(
            "op1=%d op0=%s\t%d\t%d\t%d\t%d\t%s"
            % (k[0], format(k[1], "04b"), v["total"], v["mask"], v["pred"], v["arm"], name_by_family.get(k, "-"))
        )
    # The two totals the ranking has to reconcile with, printed so the row can check the parts against the whole rather
    # than trusting the sum it just computed.
    print(
        "totals\t%d\t%d\t%d\t%d\t%d"
        % (
            len(words),
            sum(1 for w in words if not claimed_mask(w)),
            sum(1 for w in words if not claimed_pred(w)),
            sum(1 for v in ARM.values() if v),
            sum(1 for v in ARM.values() if not v),
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
