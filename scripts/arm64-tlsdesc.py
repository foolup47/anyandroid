#!/usr/bin/env python3
"""Lay out one module's TLSDESC descriptor and point the module's code at it, the way a linker would.

A `__thread` variable read with the global-dynamic model compiles, with this clang and this target, to a call
through a TLS descriptor:

    adrp x0, desc        the descriptor's address
    ldr  x1, [x0]        the descriptor's first word: the resolver
    add  x0, x0, #:lo12: the descriptor's address again, as the resolver's argument
    blr  x1              the resolver returns the offset to add to TPIDR_EL0

The object cannot know where that descriptor will live, so it leaves four relocations behind:
R_AARCH64_TLSDESC_ADR_PAGE21, _LD64_LO12, _ADD_LO12 and _CALL. This applies the first three against a
descriptor address the caller chooses, writes the descriptor itself (resolver address, module id), and leaves
_CALL alone because it marks the call rather than patching it.

The descriptor's second word is the module id, which is the resolver's argument's own word: it is what makes a
lookup per module rather than per thread. The resolver here is the harness's, not a dynamic linker's, and the
entry for this slice says so.

usage: arm64-tlsdesc.py <object> <module-id> <text-base-hex> <desc-hex> <resolver-hex> <out.text> <out.syms>
"""
import struct
import sys

SHT_SYMTAB = 2
STT_OBJECT = 1
STT_FUNC = 2
R_AARCH64_NONE = 0
R_AARCH64_TLSDESC_ADR_PAGE21 = 0x232
R_AARCH64_TLSDESC_LD64_LO12 = 0x233
R_AARCH64_TLSDESC_ADD_LO12 = 0x234
R_AARCH64_TLSDESC_CALL = 0x239


def sections(data):
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for i in range(e_shnum):
        base = e_shoff + i * e_shentsize
        (name, kind, flags, addr, off, size, link, info, align, entsize) = struct.unpack_from(
            "<IIQQQQIIQQ", data, base
        )
        out.append({"name": name, "type": kind, "flags": flags, "addr": addr, "off": off,
                    "size": size, "link": link, "entsize": entsize})
    strtab = out[e_shstrndx]
    names = data[strtab["off"]:strtab["off"] + strtab["size"]]
    for s in out:
        end = names.find(b"\0", s["name"])
        s["name"] = names[s["name"]:end].decode("ascii", "replace")
    return out


def patch_adrp(word, delta_pages):
    if delta_pages & 1:
        raise ValueError("adrp delta is not page aligned")
    value = delta_pages >> 12
    if not -(1 << 20) <= value < (1 << 20):
        raise ValueError("adrp target out of range")
    imm = value & 0x1FFFFF
    word &= ~((0x3 << 29) | (0x7FFFF << 5))
    word |= ((imm & 0x3) << 29) | (((imm >> 2) & 0x7FFFF) << 5)
    return word


def patch_imm12(word, field):
    word &= ~(0xFFF << 10)
    word |= (field & 0xFFF) << 10
    return word


def main(argv):
    if len(argv) < 8:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    module = int(argv[2])
    base = int(argv[3], 16)
    desc = int(argv[4], 16)
    resolver = int(argv[5], 16)
    secs = sections(data)
    text = next((s for s in secs if s["name"] == ".text"), None)
    symtab = next((s for s in secs if s["type"] == SHT_SYMTAB), None)
    if text is None or symtab is None:
        print("arm64-tlsdesc: no .text or no symbol table", file=sys.stderr)
        return 1
    strings = data[secs[symtab["link"]]["off"]:secs[symtab["link"]]["off"] + secs[symtab["link"]]["size"]]
    syms = []
    for i in range(symtab["size"] // symtab["entsize"]):
        at = symtab["off"] + i * symtab["entsize"]
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, at)
        end = strings.find(b"\0", name)
        syms.append((strings[name:end].decode("ascii", "replace"), info, shndx, value))

    code = bytearray(data[text["off"]:text["off"] + text["size"]])
    applied = {"page": 0, "ld64": 0, "add": 0, "call": 0}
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
            if kind not in (R_AARCH64_TLSDESC_ADR_PAGE21, R_AARCH64_TLSDESC_LD64_LO12,
                            R_AARCH64_TLSDESC_ADD_LO12, R_AARCH64_TLSDESC_CALL):
                print("arm64-tlsdesc: %s at +0x%x is a relocation this does not apply (0x%x)"
                      % (name, r_offset, kind), file=sys.stderr)
                return 1
            word, = struct.unpack_from("<I", code, r_offset)
            if kind == R_AARCH64_TLSDESC_ADR_PAGE21:
                pc_page = (base + r_offset) & ~0xFFF
                word = patch_adrp(word, (desc & ~0xFFF) - pc_page)
                applied["page"] += 1
            elif kind == R_AARCH64_TLSDESC_LD64_LO12:
                word = patch_imm12(word, (desc & 0xFFF) >> 3)
                applied["ld64"] += 1
            elif kind == R_AARCH64_TLSDESC_ADD_LO12:
                word = patch_imm12(word, desc & 0xFFF)
                applied["add"] += 1
            else:
                applied["call"] += 1
                continue
            struct.pack_into("<I", code, r_offset, word)
            print("arm64-tlsdesc: module %d %s +0x%x kind 0x%x desc 0x%x" % (module, name, r_offset, kind, desc))

    if not applied["call"]:
        print("arm64-tlsdesc: no TLSDESC call in the object, so the program does not use global-dynamic TLS",
              file=sys.stderr)
        return 1
    print("arm64-tlsdesc: module %d text 0x%x %d bytes, descriptor 0x%x, resolver 0x%x, %d page, %d ld64, %d add, %d call"
          % (module, base, len(code), desc, resolver, applied["page"], applied["ld64"], applied["add"],
             applied["call"]))
    with open(argv[6], "wb") as f:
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
    with open(argv[7], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
