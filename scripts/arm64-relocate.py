"""Apply an AArch64 object's dynamic relocations to a flat image, so a function in it can be called.

usage: arm64-relocate.py <elf> <image> [--stub name=addr]...

`p0-image.py` lays the sections out at their virtual addresses; this applies the relocations that the dynamic loader would
have applied, so a GOT slot a function jumps through holds the address it should instead of zero. Relative relocations are
resolved against the load base the image uses (its virtual addresses, so base 0), and absolute and GOT relocations against
the symbol's own value when the object defines it. A symbol the object does not define is left at zero and counted, unless
`--stub` names it and gives an address: then every slot that names it is pointed at that address, which is how a guest
implementation of a libc helper stands in for the library the object expects. A slot left at zero is a call that lands at
address 0, and the caller says so rather than pretending.
"""
import struct
import sys

RELATIVE, ABS64, GLOB_DAT, JUMP_SLOT = 1027, 257, 1025, 1026


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    stubs = {}
    rest = list(argv[3:])
    while rest:
        arg = rest.pop(0)
        if arg != "--stub" or not rest:
            print("relocate: unknown argument %s" % arg, file=sys.stderr)
            return 2
        name_, _, addr = rest.pop(0).partition("=")
        stubs[name_] = int(addr, 16)
    elf = open(argv[1], "rb").read()
    shoff, = struct.unpack_from("<Q", elf, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", elf, 0x3a)
    secs = [struct.unpack_from("<IIQQQQIIQQ", elf, shoff + i * shentsize) for i in range(shnum)]
    names = elf[secs[shstrndx][4]:]

    def name(s):
        return names[s[0]:names[s[0]:].index(b"\0") + s[0]].decode()

    by_name = {name(s): s for s in secs}
    dynsym, dynstr = by_name.get(".dynsym"), by_name.get(".dynstr")
    strtab = elf[dynstr[4]:dynstr[4] + dynstr[5]]

    def sym(i):
        nameoff, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", elf, dynsym[4] + i * 24)
        return strtab[nameoff:strtab.index(b"\0", nameoff)].decode(errors="replace"), value, shndx

    image = bytearray(open(argv[2], "rb").read())
    counts = {}
    unresolved = []
    for sec_name in (".rela.dyn", ".rela.plt"):
        section = by_name.get(sec_name)
        if not section:
            continue
        for k in range(section[5] // 24):
            r_offset, r_info, r_addend = struct.unpack_from("<QQq", elf, section[4] + k * 24)
            kind, index = r_info & 0xFFFFFFFF, r_info >> 32
            if kind == RELATIVE:
                value = r_addend
            elif kind in (ABS64, GLOB_DAT, JUMP_SLOT):
                name_, value, shndx = sym(index)
                if shndx == 0:
                    if name_ in stubs:
                        value = stubs[name_]
                    else:
                        unresolved.append(name_)
                        continue
            else:
                counts[kind] = counts.get(kind, 0) + 1
                continue
            if r_offset + 8 > len(image):
                print("relocate: relocation at 0x%x is past the image (0x%x bytes)" % (r_offset, len(image)), file=sys.stderr)
                return 1
            struct.pack_into("<Q", image, r_offset, value & 0xFFFFFFFFFFFFFFFF)
            counts[kind] = counts.get(kind, 0) + 1
    open(argv[2], "wb").write(image)
    print("relocate: applied " + ", ".join("%d of type %d" % (v, k) for k, v in sorted(counts.items())))
    if stubs:
        print("relocate: pointed every slot naming %s at the guest stub given for it" % ", ".join(sorted(stubs)))
    if unresolved:
        unique = sorted(set(unresolved))
        print("relocate: %d slot(s) name a symbol this object does not define (%s), left at zero"
              % (len(unresolved), ", ".join(unique[:6]) + ("..." if len(unique) > 6 else "")))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
