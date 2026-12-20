#!/usr/bin/env python3
"""The loader's patch-site list, as file offsets and instruction lengths (docs/DECISIONS.md entry 531).

    scripts/luanti-patch-sites.py <object> <text-vaddr> <text-offset> <site-list>

Why: the loader reports each site by the address it was found at, which moves with the load base, so a list in that form
cannot be compared between runs. The offset of a site inside the object's `.text` and the length of the instruction there are
properties of the object, so this converts one into the other and the row can compare the loader's list against a pinned file
instead of against itself.
"""

import struct
import sys


def text_of(path):
    blob = open(path, "rb").read()
    shoff = struct.unpack_from("<Q", blob, 0x28)[0]
    shentsize = struct.unpack_from("<H", blob, 0x3A)[0]
    shnum = struct.unpack_from("<H", blob, 0x3C)[0]
    shstrndx = struct.unpack_from("<H", blob, 0x3E)[0]

    def sh(i):
        return struct.unpack_from("<IIQQQQIIQQ", blob, shoff + i * shentsize)

    names_at = sh(shstrndx)[4]

    def name(i):
        at = names_at + sh(i)[0]
        return blob[at:blob.index(b"\0", at)].decode()

    for i in range(shnum):
        if name(i) == ".text":
            fields = sh(i)
            return fields[3], fields[4], fields[5]
    raise SystemExit("luanti-patch-sites: %s has no .text section" % path)


def main(argv):
    if len(argv) != 5:
        raise SystemExit("usage: luanti-patch-sites.py <object> <text-vaddr> <text-offset> <site-list>")
    object_path, vaddr, offset, sites = argv[1], int(argv[2], 0), int(argv[3], 0), argv[4]
    _vaddr, _offset, size = text_of(object_path)
    file_size = len(open(object_path, "rb").read())
    if _vaddr != vaddr or _offset != offset:
        raise SystemExit(
            "luanti-patch-sites: %s states .text at vaddr %#x, offset %#x; the arguments say %#x, %#x"
            % (object_path, _vaddr, _offset, vaddr, offset))
    base = guard = None
    rows = []
    for line in open(sites, encoding="utf-8"):
        fields = line.split()
        if not fields:
            continue
        if fields[0] == "base":
            base = int(fields[1], 0)
        elif fields[0] == "guard":
            guard = int(fields[1], 0)
        else:
            rows.append((int(fields[0], 0), int(fields[1])))
    if base is None:
        raise SystemExit("luanti-patch-sites: %s carries no base line" % sites)
    out = []
    for at, length in rows:
        file_at = offset + (at - base - vaddr)
        # The bound is the file, not the section: a site whose instruction runs past the end of .text into the bytes that
        # follow it is still a site the loader patched, and the oracle reads the same bytes.
        if file_at < 0 or file_at + length > file_size:
            raise SystemExit(
                "luanti-patch-sites: the site at %#x lands at file offset %#x, outside the file" % (at, file_at))
        out.append((file_at, length))
    print("luanti-patch-sites: %s: %d site(s) in .text, guard %#x, base %#x"
          % (object_path, len(out), guard or 0, base))
    for file_at, length in out:
        print("%#x %d" % (file_at, length))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
