#!/usr/bin/env python3
"""Name the function that holds an offset in a shim DLL, from the symbol map the Windows link writes.

The fault handler reports `loader fault: exception code 0xc0000005 at 0x..., which is anyandroid_shim.dll + 0x3a76`, and
nothing on a Linux host can turn that offset into a name: the DLL is built only where the Windows link succeeds. The map is
written by that same link (`/MAP`), so the map and the image cannot disagree about where a function starts, and a row can
read the offset out of the fault file and print the function here rather than shipping the resolution inside the loader,
where a mistake could break a load (docs/DECISIONS.md entry 780).

usage: shim-map-lookup.py <map file> <offset hex>
Prints `<function> + 0x<delta>` for the function containing the offset, or one of:
  `the map holds no preferred load address`      the header line is missing
  `the offset 0x... is past the last function`    outside every function the map records
  `the offset 0x... is before the first function` before the lowest address in the map
"""
import re
import sys

# A public-symbol row of an MSVC map: ` 0001:00000000  _name  0000000180001000 f   obj:lib`
ROW = re.compile(r"^\s+([0-9a-fA-F]{4}):([0-9a-fA-F]{8})\s+(\S+)\s+([0-9a-fA-F]{16})\b")
PREFERRED = re.compile(r"Preferred load address is\s+([0-9a-fA-F]+)")


def parse(path):
    """(preferred base, [(absolute address, name)]) from a map, sorted by address."""
    base = None
    symbols = []
    for line in open(path, encoding="utf-8", errors="replace"):
        if base is None:
            found = PREFERRED.search(line)
            if found:
                base = int(found.group(1), 16)
                continue
        row = ROW.match(line)
        if row:
            symbols.append((int(row.group(4), 16), row.group(3)))
    symbols.sort()
    return base, symbols


def lookup(path, offset):
    base, symbols = parse(path)
    if base is None:
        return "the map holds no preferred load address"
    if not symbols:
        return "the map records no function"
    address = base + offset
    if address < symbols[0][0]:
        return "the offset 0x{:x} is before the first function".format(offset)
    best = None
    for start, name in symbols:
        if start <= address:
            best = (start, name)
        else:
            break
    if best is None:
        return "the offset 0x{:x} is before the first function".format(offset)
    start, name = best
    delta = address - start
    if delta > 0x10000:
        # A gap this large is not a function body: the offset falls after the last recorded symbol and before the next one,
        # which is data or padding rather than code, and naming the previous function would be a guess.
        return "the offset 0x{:x} is past the last function".format(offset)
    return "{} + 0x{:x}".format(name, delta)


def main(argv):
    if len(argv) != 3:
        print("usage: shim-map-lookup.py <map file> <offset hex>", file=sys.stderr)
        return 2
    try:
        offset = int(argv[2], 16)
    except ValueError:
        print("shim map: the offset {!r} is not hexadecimal".format(argv[2]), file=sys.stderr)
        return 2
    try:
        print(lookup(argv[1], offset))
    except OSError as error:
        print("shim map: {} cannot be read: {}".format(argv[1], error), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
