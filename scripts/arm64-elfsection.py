#!/usr/bin/env python3
"""Write one named section of an ELF object to a file, and print where it sits in the image.

The CFI reader works on a bare table plus the address that table has in the image, because a pc-relative field is
relative to that address. This is how the table gets out of the object, and it is also how the language-specific
data area gets out.

usage: arm64-elfsection.py <object> <section-name> <out.bin>
"""
import struct
import sys

SHT_NOBITS = 8


def sections(data):
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for i in range(e_shnum):
        base = e_shoff + i * e_shentsize
        (name, kind, flags, addr, off, size, link, info, align, entsize) = struct.unpack_from(
            "<IIQQQQIIQQ", data, base)
        out.append({"index": i, "name": name, "type": kind, "addr": addr, "off": off, "size": size})
    strtab = next(s for s in out if s["index"] == e_shstrndx)
    for s in out:
        end = data.index(b"\0", strtab["off"] + s["name"])
        s["name"] = data[strtab["off"] + s["name"]:end].decode("ascii", "replace")
    return out


def main(argv):
    if len(argv) < 4:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    secs = sections(data)
    want = argv[2]
    sec = next((s for s in secs if s["name"] == want), None)
    if sec is None:
        print("arm64-elfsection: no section named %r" % want, file=sys.stderr)
        return 1
    if sec["type"] == SHT_NOBITS:
        print("arm64-elfsection: %s occupies no bytes" % want, file=sys.stderr)
        return 1
    body = data[sec["off"]:sec["off"] + sec["size"]]
    open(argv[3], "wb").write(body)
    print("arm64-elfsection: %s at 0x%x, %d bytes" % (want, sec["addr"], len(body)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
