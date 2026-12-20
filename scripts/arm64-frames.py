#!/usr/bin/env python3
"""Check that a compiled fixture's nested frames survived compilation, in the object itself.

    scripts/arm64-frames.py <object.o> <function>...

For each function named, the object has to carry it as a FUNC symbol with a nonzero size, and each function has to
contain a `bl` whose target is the next one named. That is what "the frames are in the object" means: a symbol with
its own range and a call that reaches it. A compiler that inlines a frame removes the symbol, and this refuses
rather than reporting a call chain it did not find.

Why it exists: fixtures/arm64/b3 is built at -O2, and at -O2 its `inner` and `middle` are inlined into the function
that catches, so the object does not carry the frames its source writes (docs/DECISIONS.md entry 202). A fixture for
the B3 acceptance sentence has to be checked in the object that gets built, not in its source.
"""
import struct
import sys

BL = 0x94000000
BL_MASK = 0xFC000000


def sections(data):
    shoff, = struct.unpack_from("<Q", data, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for index in range(shnum):
        name, kind, flags, addr, offset, size, link, info, align, entsize = struct.unpack_from(
            "<IIQQQQIIQQ", data, shoff + index * shentsize)
        out.append((name, kind, addr, offset, size, link, entsize))
    names_at = out[shstrndx][3]
    def label(entry):
        start = names_at + entry[0]
        return data[start:data.index(b"\0", start)].decode()
    return [(label(e),) + e[1:] for e in out]


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    args = argv[2:]
    funcs_path = None
    if args[:1] == ["--funcs"]:
        funcs_path = args[1]
        args = args[2:]
    wanted = args
    table = sections(data)
    symtab = next((s for s in table if s[0] == ".symtab"), None)
    if symtab is None:
        print("arm64 frames: %s has no .symtab, so the frames cannot be named in it" % argv[1], file=sys.stderr)
        return 1
    strings = table[symtab[5]]
    symbols = {}
    every = []
    for i in range(symtab[4] // 24):
        st_name, st_info, st_other, st_shndx, st_value, st_size = struct.unpack_from(
            "<IBBHQQ", data, symtab[3] + i * 24)
        if st_shndx == 0 or not st_name or st_info & 0xF != 2:
            continue
        start = strings[3] + st_name
        name = data[start:data.index(b"\0", start)].decode()
        if st_size:
            every.append((st_value, st_size, name))
        for target in wanted:
            if target in name and name not in symbols:
                symbols[name] = (st_value, st_size)
    found = {}
    for name, (value, size) in symbols.items():
        for target in wanted:
            if target in name:
                found[target] = (value, size, name)
    missing = [name for name in wanted if name not in found]
    if missing:
        print("arm64 frames: the object carries no %s: it was inlined, so this object does not hold the frames the "
              "fixture writes" % ", ".join(missing), file=sys.stderr)
        return 1
    if funcs_path:
        # the same shape scripts/arm64-cfi.py --match-symbols reads: address, size, name
        with open(funcs_path, "w", encoding="utf-8", newline="\n") as handle:
            for value, size, name in sorted(every):
                handle.write("%x %x %s\n" % (value, size, name))
    text = next(s for s in table if s[0] == ".text")
    for name in wanted:
        value, size, mangled = found[name]
        print("arm64 frames: %s at 0x%x, %d bytes, as %s" % (name, value, size, mangled))
        if size == 0:
            print("arm64 frames: %s has no extent in the object" % name, file=sys.stderr)
            return 1
    ok = True
    # In an object the displacement of a call is left to the linker, so the callee is named by a relocation and not
    # by the instruction: R_AARCH64_CALL26 is 283. A linked image has resolved them, and then the immediate is read.
    rela = next((s for s in table if s[0] == ".rela.text"), None)
    calls = {}
    if rela is not None:
        rel_symtab = table[rela[5]]
        rel_strings = table[rel_symtab[5]]
        for i in range(rela[4] // 24):
            r_offset, r_info, r_addend = struct.unpack_from("<QQq", data, rela[3] + i * 24)
            kind = r_info & 0xFFFFFFFF
            sym = r_info >> 32
            if kind != 283:
                continue
            st_name, = struct.unpack_from("<I", data, rel_symtab[3] + sym * 24)
            start = rel_strings[3] + st_name
            calls[r_offset] = data[start:data.index(b"\0", start)].decode()
    for caller, callee in zip(wanted, wanted[1:]):
        value, size, _ = found[caller]
        hit = [at for at, name in calls.items() if value <= at < value + size and callee in name]
        if not hit:
            print("arm64 frames: %s contains no call to %s" % (caller, callee), file=sys.stderr)
            ok = False
            continue
        print("arm64 frames: %s calls %s with a bl at 0x%x" % (caller, callee, hit[0]))
    if not ok:
        return 1
    print("arm64 frames: %s, all in the object, each reached by a bl from the one before" % ", ".join(wanted))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
