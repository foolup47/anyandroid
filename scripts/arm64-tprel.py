#!/usr/bin/env python3
"""Apply the local-exec TLS relocations of an AArch64 object, the way a static linker does, and write its code.

A `__thread` variable read with the local-exec model compiles to `mrs x, TPIDR_EL0` and two `add`s whose
immediates carry the variable's offset inside the thread's block. The assembler cannot know that offset, so it
leaves the immediates at zero and records a relocation for each: R_AARCH64_TLSLE_ADD_TPREL_HI12 carries the
offset's high twelve bits and R_AARCH64_TLSLE_ADD_TPREL_LO12_NC the low twelve. A linker resolves both against
the symbol's offset in the TLS block. This does the same, on the object, with no linker on the host, and prints
every patch it made so the log shows which offsets the compiled code really used.

Only those two relocation kinds are applied. Anything else in the object stops the run rather than being
silently left unapplied, because a program run with a relocation missing is not the program the compiler wrote.

usage: arm64-tprel.py <object> <out.text> <out.syms>
"""
import struct
import sys

SHT_SYMTAB = 2
STT_OBJECT = 1
STT_FUNC = 2
R_AARCH64_TLSLE_ADD_TPREL_HI12 = 0x225
R_AARCH64_TLSLE_ADD_TPREL_LO12_NC = 0x227
R_AARCH64_NONE = 0


def sections(data):
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    out = []
    for i in range(e_shnum):
        base = e_shoff + i * e_shentsize
        (name, kind, flags, addr, off, size, link, info, align, entsize) = struct.unpack_from(
            "<IIQQQQIIQQ", data, base
        )
        out.append(
            {"name": name, "type": kind, "flags": flags, "addr": addr, "off": off,
             "size": size, "link": link, "entsize": entsize}
        )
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
    if data[:4] != b"\x7fELF" or data[4] != 2:
        print("arm64-tprel: not a 64-bit ELF object", file=sys.stderr)
        return 1
    secs = sections(data)
    text = next((s for s in secs if s["name"] == ".text"), None)
    symtab = next((s for s in secs if s["type"] == SHT_SYMTAB), None)
    if text is None or symtab is None:
        print("arm64-tprel: no .text or no symbol table", file=sys.stderr)
        return 1
    strings = data[secs[symtab["link"]]["off"]:secs[symtab["link"]]["off"] + secs[symtab["link"]]["size"]]
    syms = []
    for i in range(symtab["size"] // symtab["entsize"]):
        base = symtab["off"] + i * symtab["entsize"]
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, base)
        end = strings.find(b"\0", name)
        syms.append((strings[name:end].decode("ascii", "replace"), info, shndx, value))

    code = bytearray(data[text["off"]:text["off"] + text["size"]])
    patches = 0
    for sec in secs:
        if not sec["name"].startswith(".rela"):
            continue
        target = sec["name"][5:]
        if target != ".text":
            print("arm64-tprel: relocations against %s are not applied here" % target, file=sys.stderr)
            return 1
        for i in range(sec["size"] // sec["entsize"]):
            base = sec["off"] + i * sec["entsize"]
            r_offset, r_info, r_addend = struct.unpack_from("<QQq", data, base)
            kind = r_info & 0xFFFFFFFF
            index = r_info >> 32
            if kind == R_AARCH64_NONE:
                continue
            if kind not in (R_AARCH64_TLSLE_ADD_TPREL_HI12, R_AARCH64_TLSLE_ADD_TPREL_LO12_NC):
                name = syms[index][0]
                print("arm64-tprel: %s at +0x%x is a relocation this does not apply (0x%x)" % (name, r_offset, kind),
                      file=sys.stderr)
                return 1
            name, info, shndx, value = syms[index]
            tprel = value + r_addend
            field = (tprel >> 12) & 0xFFF if kind == R_AARCH64_TLSLE_ADD_TPREL_HI12 else tprel & 0xFFF
            at = r_offset
            word, = struct.unpack_from("<I", code, at)
            word = (word & ~(0xFFF << 10)) | ((field & 0xFFF) << 10)
            struct.pack_into("<I", code, at, word)
            which = "hi12" if kind == R_AARCH64_TLSLE_ADD_TPREL_HI12 else "lo12"
            print("arm64-tprel: %s +0x%x %s tprel 0x%x field 0x%x" % (name, r_offset, which, tprel, field))
            patches += 1
    if patches == 0:
        print("arm64-tprel: no TLS relocations in the object, so the program does not use __thread",
              file=sys.stderr)
        return 1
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
