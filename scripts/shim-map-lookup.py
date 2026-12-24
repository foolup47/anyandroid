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
    """(preferred base, [(absolute address, name)]) from a map, sorted by address.

    Absolute symbols are dropped rather than read. A real MSVC map carries rows like
    `0000:00000000  ___guard_fids_table  0000000000000000  <absolute>`, and a table that keeps them makes address zero the
    nearest preceding symbol for everything below the first real function - so an offset of 0 was answered `past the last
    function`, which is the instrument stating something untrue (docs/DECISIONS.md entry 781). A symbol is kept only when it
    sits inside the image: at or above the preferred load address, and in a section that is not 0000.
    """
    base = None
    symbols = []
    for line in open(path, encoding="utf-8", errors="replace"):
        if base is None:
            found = PREFERRED.search(line)
            if found:
                base = int(found.group(1), 16)
                continue
        row = ROW.match(line)
        if not row:
            continue
        if row.group(1) == "0000":
            continue
        address = int(row.group(4), 16)
        if base is not None and address < base:
            continue
        symbols.append((address, row.group(3)))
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
    if address >= base and not any(start <= address for start, _ in symbols):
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


SELF_TEST_MAP = """ anyandroid_shim

 Preferred load address is 0000000180000000

  Address         Publics by Value              Rva+Base               Lib:Object

 0000:00000000       ___guard_fids_table        0000000000000000     <absolute>
 0001:00001000       _DllMainCRTStartup         0000000180001000 f   libvcruntime:crtexe.obj
 0001:00002000       shim_answer_public         0000000180002000 f   anyandroid_shim:windows.obj

  Static symbols

 0001:00003000       shim_answer_static         0000000180003000 f   anyandroid_shim:lib.obj
"""


def self_test():
    """Four offsets against a map written here: inside a static, inside a public, below the first, past the last."""
    import tempfile
    import os
    handle, path = tempfile.mkstemp(suffix=".map")
    with os.fdopen(handle, "w", encoding="utf-8") as out:
        out.write(SELF_TEST_MAP)
    cases = [
        (0x3000, "shim_answer_static + 0x0", "an offset inside a static symbol's own range"),
        (0x2000, "shim_answer_public + 0x0", "an offset inside a public symbol's own range"),
        (0x800, "the offset 0x800 is before the first function", "an offset below the first function in the image"),
        (0x20000, "the offset 0x20000 is past the last function", "an offset past the last function"),
    ]
    failures = 0
    try:
        for offset, want, why in cases:
            got = lookup(path, offset)
            if got == want:
                print("shim map: {}: 0x{:x} -> {}".format(why, offset, got))
            else:
                print("shim map: FAILED: {}: 0x{:x} gave {!r}, not {!r}".format(why, offset, got, want))
                failures += 1
    finally:
        os.unlink(path)
    if failures:
        print("shim map: {} case(s) failed".format(failures))
        return 1
    print("shim map: the static block is read, the public block is read, and both refusals fire")
    return 0


def main(argv):
    if len(argv) == 2 and argv[1] == "--self-test":
        return self_test()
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
