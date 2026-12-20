#!/usr/bin/env python3
"""Point a hand-written TLSGD fixture's `__tls_get_addr` call at the harness's resolver.

The fixture's call is an undefined symbol, so the assembler leaves an R_AARCH64_CALL26 relocation against it.
There is no linker here, so this applies that one relocation to the address the harness services and stops on
any other relocation kind: a program run with a relocation missing is not the program that was written.

usage: arm64-tlsgd.py <object> <resolver-hex> <out.text> <out.syms>
"""
import struct
import sys

SHT_SYMTAB = 2
STT_OBJECT = 1
STT_FUNC = 2
R_AARCH64_NONE = 0
R_AARCH64_CALL26 = 0x11B
R_AARCH64_ADR_PREL_PG_HI21 = 0x113
R_AARCH64_ADD_ABS_LO12_NC = 0x115


def sections(data):
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for i in range(e_shnum):
        base = e_shoff + i * e_shentsize
        (name, kind, flags, addr, off, size, link, info, align, entsize) = struct.unpack_from(
            "<IIQQQQIIQQ", data, base)
        out.append({"name": name, "type": kind, "flags": flags, "addr": addr, "off": off,
                    "size": size, "link": link, "entsize": entsize})
    strtab = out[e_shstrndx]
    names = data[strtab["off"]:strtab["off"] + strtab["size"]]
    for s in out:
        end = names.find(b"\0", s["name"])
        s["name"] = names[s["name"]:end].decode("ascii", "replace")
    return out


def main(argv):
    if len(argv) < 5:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    resolver = int(argv[2], 16)
    secs = sections(data)
    text = next((s for s in secs if s["name"] == ".text"), None)
    symtab = next((s for s in secs if s["type"] == SHT_SYMTAB), None)
    if text is None or symtab is None:
        print("arm64-tlsgd: no .text or no symbol table", file=sys.stderr)
        return 1
    strings = data[secs[symtab["link"]]["off"]:secs[symtab["link"]]["off"] + secs[symtab["link"]]["size"]]
    syms = []
    for i in range(symtab["size"] // symtab["entsize"]):
        at = symtab["off"] + i * symtab["entsize"]
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, at)
        end = strings.find(b"\0", name)
        syms.append((strings[name:end].decode("ascii", "replace"), info, shndx, value))

    code = bytearray(data[text["off"]:text["off"] + text["size"]])
    applied = 0
    for sec in secs:
        if sec["name"] != ".rela.text":
            continue
        for i in range(sec["size"] // sec["entsize"]):
            at = sec["off"] + i * sec["entsize"]
            r_offset, r_info, r_addend = struct.unpack_from("<QQq", data, at)
            kind = r_info & 0xFFFFFFFF
            index = r_info >> 32
            if kind == R_AARCH64_NONE:
                continue
            name = syms[index][0]
            if kind in (R_AARCH64_ADR_PREL_PG_HI21, R_AARCH64_ADD_ABS_LO12_NC):
                # A page-relative reference to a label in the same section: the assembler left it because the
                # symbol is section-relative. The blob is loaded at 0, so the target is the symbol plus addend.
                target = syms[index][3] + r_addend
                word, = struct.unpack_from("<I", code, r_offset)
                if kind == R_AARCH64_ADR_PREL_PG_HI21:
                    value = ((target & ~0xFFF) - (r_offset & ~0xFFF)) >> 12
                    imm = value & 0x1FFFFF
                    word &= ~((0x3 << 29) | (0x7FFFF << 5))
                    word |= ((imm & 0x3) << 29) | (((imm >> 2) & 0x7FFFF) << 5)
                else:
                    word = (word & ~(0xFFF << 10)) | ((target & 0xFFF) << 10)
                struct.pack_into("<I", code, r_offset, word)
                print("arm64-tlsgd: %s +0x%x page/lo12 to 0x%x" % (name, r_offset, target))
                applied += 1
                continue
            if kind != R_AARCH64_CALL26:
                print("arm64-tlsgd: %s at +0x%x is a relocation this does not apply (0x%x)"
                      % (name, r_offset, kind), file=sys.stderr)
                return 1
            word, = struct.unpack_from("<I", code, r_offset)
            here = r_offset
            delta = resolver - here
            if delta & 3 or not -(1 << 27) <= delta < (1 << 27):
                print("arm64-tlsgd: %s at +0x%x is out of range of the call" % (name, r_offset), file=sys.stderr)
                return 1
            word = (word & 0xFC000000) | ((delta >> 2) & 0x03FFFFFF)
            struct.pack_into("<I", code, r_offset, word)
            print("arm64-tlsgd: %s +0x%x call to resolver 0x%x" % (name, r_offset, resolver))
            applied += 1
    if not applied:
        print("arm64-tlsgd: no call to apply, so the fixture does not use __tls_get_addr", file=sys.stderr)
        return 1
    with open(argv[3], "wb") as f:
        f.write(bytes(code))
    lines = []
    for name, info, shndx, value in syms:
        if not name or info & 0xF not in (0, STT_FUNC, STT_OBJECT):
            continue
        if not (text["addr"] <= value < text["addr"] + text["size"]):
            continue
        # Assembler temporaries are named by the compiler, not by the object, so a golden that carried them would be
        # a golden for one compiler (docs/DECISIONS.md entry 642).
        if name.startswith("$"):
            continue
        lines.append("%s %016x" % (name, value - text["addr"]))
    with open(argv[4], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
