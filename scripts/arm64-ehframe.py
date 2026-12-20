#!/usr/bin/env python3
"""Extract a fixture's .eh_frame and apply the relocations that table carries.

A .eh_frame in an object is not finished: each FDE's initial location and each CIE's pointer are written by the
linker, and the object holds them as R_AARCH64_PREL32 relocations against the code section. There is no AArch64
linker on this host, so this applies them the way one would - value = symbol + addend - place - and writes the
table out ready to be read.

usage: arm64-ehframe.py <object> <out.eh_frame> <out.syms>
"""
import struct
import sys

SHT_SYMTAB = 2
STT_OBJECT = 1
STT_FUNC = 2
R_AARCH64_NONE = 0
R_AARCH64_ABS32 = 0x101
R_AARCH64_PREL32 = 0x105
R_AARCH64_PREL64 = 0x104


def sections(data):
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for i in range(e_shnum):
        base = e_shoff + i * e_shentsize
        (name, kind, flags, addr, off, size, link, info, align, entsize) = struct.unpack_from(
            "<IIQQQQIIQQ", data, base)
        out.append({"index": i, "name": name, "type": kind, "flags": flags, "addr": addr,
                    "off": off, "size": size, "link": link, "info": info, "entsize": entsize})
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
    frame = next((s for s in secs if s["name"] == ".eh_frame"), None)
    symtab = next((s for s in secs if s["type"] == SHT_SYMTAB), None)
    if frame is None or symtab is None:
        print("arm64-ehframe: no .eh_frame or no symbol table", file=sys.stderr)
        return 1
    strings = data[secs[symtab["link"]]["off"]:secs[symtab["link"]]["off"] + secs[symtab["link"]]["size"]]
    syms = []
    for i in range(symtab["size"] // symtab["entsize"]):
        at = symtab["off"] + i * symtab["entsize"]
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, at)
        end = strings.find(b"\0", name)
        syms.append((strings[name:end].decode("ascii", "replace"), info, shndx, value))

    table = bytearray(data[frame["off"]:frame["off"] + frame["size"]])
    applied = 0
    for sec in secs:
        if not sec["name"].startswith(".rela"):
            continue
        if sec["name"][5:] != ".eh_frame":
            continue
        for i in range(sec["size"] // sec["entsize"]):
            at = sec["off"] + i * sec["entsize"]
            r_offset, r_info, r_addend = struct.unpack_from("<QQq", data, at)
            kind = r_info & 0xFFFFFFFF
            index = r_info >> 32
            if kind == R_AARCH64_NONE:
                continue
            if kind not in (R_AARCH64_PREL32, R_AARCH64_ABS32, R_AARCH64_PREL64):
                print("arm64-ehframe: relocation 0x%x at +0x%x is not one this applies" % (kind, r_offset),
                      file=sys.stderr)
                return 1
            name, info, shndx, value = syms[index]
            target = value + r_addend
            place = frame["addr"] + r_offset
            if kind == R_AARCH64_PREL64:
                # an eight-byte pc-relative reference, which is how a compiler-emitted .eh_frame names the
                # personality routine (through DW.ref.__gxx_personality_v0) and the language-specific table
                word = target - place
                struct.pack_into("<q", table, r_offset, word)
                print("arm64-ehframe: %s +0x%x kind 0x%x -> 0x%x" % (name, r_offset, kind, word & 0xFFFFFFFFFFFFFFFF))
                applied += 1
                continue
            word = target - place if kind == R_AARCH64_PREL32 else target
            struct.pack_into("<i" if kind == R_AARCH64_PREL32 else "<I", table, r_offset, word)
            print("arm64-ehframe: %s +0x%x kind 0x%x -> 0x%x" % (name, r_offset, kind, word & 0xFFFFFFFF))
            applied += 1
    if applied == 0:
        print("arm64-ehframe: the object's .eh_frame carries no relocations, so the table is copied as it stands")
    with open(argv[2], "wb") as f:
        f.write(bytes(table))
    lines = []
    text = next((s for s in secs if s["name"] == ".text"), None)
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
    print("arm64-ehframe: .eh_frame %d bytes, %d relocation(s) applied" % (len(table), applied))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
