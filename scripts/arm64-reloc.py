#!/usr/bin/env python3
"""Apply the code relocations a compiled AArch64 object leaves, the way a static linker would.

An object compiled on its own refers to its own code and data by relocations the assembler cannot resolve: a
call to a function in the same section, a page-relative reference to a label. There is no aarch64 linker on this
host, so this applies the four kinds a fixture of ours uses, against symbols in the object's own `.text`:

  R_AARCH64_CALL26 / R_AARCH64_JUMP26   a branch, offset in instructions from the branch itself
  R_AARCH64_ADR_PREL_PG_HI21            the page of a target, relative to the page of the instruction
  R_AARCH64_ADD_ABS_LO12_NC             the low twelve bits of a target

Any other kind stops the run: a program run with a relocation missing is not the program the compiler wrote, and
an unapplied call is a branch to itself, which is a loop rather than an answer.

usage: arm64-reloc.py <object> <out.text> <out.syms>
"""
import struct
import sys

SHT_SYMTAB = 2
STT_OBJECT = 1
STT_FUNC = 2
R_AARCH64_NONE = 0
R_AARCH64_CALL26 = 0x11B
R_AARCH64_JUMP26 = 0x1A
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
    if len(argv) < 4:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    secs = sections(data)
    text = next((s for s in secs if s["name"] == ".text"), None)
    symtab = next((s for s in secs if s["type"] == SHT_SYMTAB), None)
    if text is None or symtab is None:
        print("arm64-reloc: no .text or no symbol table", file=sys.stderr)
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
            name, info, shndx, value = syms[index]
            target = value + r_addend
            word, = struct.unpack_from("<I", code, r_offset)
            if kind in (R_AARCH64_CALL26, R_AARCH64_JUMP26):
                delta = target - r_offset
                if delta & 3 or not -(1 << 27) <= delta < (1 << 27):
                    print("arm64-reloc: %s at +0x%x is out of range of the branch" % (name, r_offset),
                          file=sys.stderr)
                    return 1
                word = (word & 0xFC000000) | ((delta >> 2) & 0x03FFFFFF)
            elif kind == R_AARCH64_ADR_PREL_PG_HI21:
                v = ((target & ~0xFFF) - (r_offset & ~0xFFF)) >> 12
                imm = v & 0x1FFFFF
                word &= ~((0x3 << 29) | (0x7FFFF << 5))
                word |= ((imm & 0x3) << 29) | (((imm >> 2) & 0x7FFFF) << 5)
            elif kind == R_AARCH64_ADD_ABS_LO12_NC:
                word = (word & ~(0xFFF << 10)) | ((target & 0xFFF) << 10)
            else:
                print("arm64-reloc: %s at +0x%x is a relocation this does not apply (0x%x)"
                      % (name, r_offset, kind), file=sys.stderr)
                return 1
            struct.pack_into("<I", code, r_offset, word)
            print("arm64-reloc: %s +0x%x kind 0x%x -> 0x%x" % (name, r_offset, kind, target))
            applied += 1
    print("arm64-reloc: %d relocation(s) applied, %d bytes of code" % (applied, len(code)))
    with open(argv[2], "wb") as f:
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
    with open(argv[3], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
