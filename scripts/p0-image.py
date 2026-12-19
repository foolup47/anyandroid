#!/usr/bin/env python3
"""Build the flat memory image the P0 harness runs against, from an ELF's own program headers.

The interpreter's memory is one byte vector indexed by address, so the image is as long as the highest address any loadable
segment reaches. Every PT_LOAD segment is copied to its virtual address; nothing is relocated, because this object's
relocations are all in data and none in `.text` (docs/DECISIONS.md entry 615). A segment whose file size is smaller than its
memory size is zero-filled by the vector, which is what the loader would do for .bss.

usage: p0-image.py <elf> <out> [extra-bytes]
"""
import struct
import sys


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    extra = int(argv[3]) if len(argv) > 3 else 0x20000
    data = open(argv[1], "rb").read()
    if data[:4] != b"\x7fELF" or data[4] != 2:
        print("p0-image: not a 64-bit ELF", file=sys.stderr)
        return 1
    e_phoff, = struct.unpack_from("<Q", data, 0x20)
    e_phentsize, e_phnum = struct.unpack_from("<HH", data, 0x36)
    loads = []
    for i in range(e_phnum):
        base = e_phoff + i * e_phentsize
        p_type, flags, off, vaddr, paddr, filesz, memsz, align = struct.unpack_from("<IIQQQQQQ", data, base)
        if p_type == 1:
            loads.append((vaddr, off, filesz, memsz))
    if not loads:
        print("p0-image: the object has no PT_LOAD segment", file=sys.stderr)
        return 1
    top = max(v + m for v, o, f, m in loads)
    size = (top + extra + 0xFFF) & ~0xFFF
    image = bytearray(size)
    for vaddr, off, filesz, memsz in loads:
        image[vaddr:vaddr + filesz] = data[off:off + filesz]
    open(argv[2], "wb").write(bytes(image))
    print("p0-image: %d loadable segment(s), top 0x%x, image %d bytes" % (len(loads), top, size))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
