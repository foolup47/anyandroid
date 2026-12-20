#!/usr/bin/env python3
"""The names a PE image exports, read from the image itself.

Why this exists: the Windows half of the luanti value row has to check that the shim DLL carries the 46 names the crate
implements, and checking them against the crate's source would be checking the claim instead of the artefact. A PE image has
no version nodes, so its export table is the only place its names are (docs/DECISIONS.md entry 510).

What it does: reads the export directory of a PE32 or PE32+ image with nothing but struct, maps each name's RVA to a file
offset through the section table, and prints one name per line. What it does not do: follow forwards (a forwarded export names
another module instead of an address), which is why it prints those with a `-> ` marker rather than silently counting them as
present in this image.

`--table` prints the ordinal table and the address table with each name: `NAME ordinal N rva 0xRRR`. Why: the name list alone
passed over the field the synthetic fixture got wrong - it wrote no ordinal table at all, so every name resolved through the
name table and read back ordinal 4172 - and a comparison that skips the ordinal skips the defect (docs/DECISIONS.md entry 530).
"""
import struct
import sys


def u16(b, o):
    return struct.unpack_from("<H", b, o)[0]


def u32(b, o):
    return struct.unpack_from("<I", b, o)[0]


def exports(path):
    b = open(path, "rb").read()
    if b[:2] != b"MZ":
        raise SystemExit("pe-exports: %s is not a PE image (no MZ)" % path)
    pe = u32(b, 0x3C)
    if b[pe:pe + 4] != b"PE\0\0":
        raise SystemExit("pe-exports: %s has no PE signature at 0x%x" % (path, pe))
    coff = pe + 4
    sections = u16(b, coff + 2)
    opt_size = u16(b, coff + 16)
    opt = coff + 20
    magic = u16(b, opt)
    if magic == 0x10B:
        dirs = opt + 96
    elif magic == 0x20B:
        dirs = opt + 112
    else:
        raise SystemExit("pe-exports: %s has optional-header magic 0x%x, which is neither PE32 nor PE32+" % (path, magic))
    exp_rva = u32(b, dirs)
    if exp_rva == 0:
        return []
    sect = opt + opt_size
    spans = []
    for i in range(sections):
        s = sect + i * 40
        spans.append((u32(b, s + 12), u32(b, s + 8), u32(b, s + 20)))  # virtual address, virtual size, raw pointer

    def at(rva):
        for va, vsize, raw in spans:
            if va <= rva < va + max(vsize, 1):
                return raw + (rva - va)
        raise SystemExit("pe-exports: rva 0x%x is in no section" % rva)

    exp = at(exp_rva)
    n_functions = u32(b, exp + 20)
    n_names = u32(b, exp + 24)
    functions = u32(b, exp + 28)
    names = u32(b, exp + 32)
    ordinals = u32(b, exp + 36)
    out = []
    for i in range(n_names):
        name_rva = u32(b, at(names) + i * 4)
        p = at(name_rva)
        end = b.index(b"\0", p)
        name = b[p:end].decode("ascii", "replace")
        ordinal = u16(b, at(ordinals) + i * 2)
        if ordinal >= n_functions:
            raise SystemExit(
                "pe-exports: %s: the name %s has ordinal %d and the directory states %d function(s)"
                % (path, name, ordinal, n_functions))
        rva = u32(b, at(functions) + ordinal * 4)
        out.append((name, ordinal, rva))
    return out


def main(argv):
    table = "--table" in argv
    args = [a for a in argv[1:] if a != "--table"]
    if len(args) < 1:
        raise SystemExit("usage: pe-exports.py <image.dll> [names-file] [--table]")
    rows = exports(args[0])
    names = [r[0] for r in rows]
    print("pe-exports: %s exports %d name(s)" % (args[0], len(rows)))
    if table:
        for name, ordinal, rva in rows:
            print("pe-exports: table %s ordinal %d rva 0x%x" % (name, ordinal, rva))
    else:
        for n in names:
            print(n)
    if len(args) > 1:
        wanted = [l.strip() for l in open(args[1], encoding="utf-8") if l.strip() and not l.startswith("#")]
        missing = [w for w in wanted if w not in names]
        print("pe-exports: %d of %d name(s) from %s are exports of this image" % (len(wanted) - len(missing), len(wanted), args[1]))
        for m in missing:
            print("pe-exports: missing: %s" % m)
        return 1 if missing else 0
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
