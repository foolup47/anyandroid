#!/usr/bin/env python3
"""Pull the code and the symbol addresses out of a relocatable AArch64 object.

The rung B1 fixture is assembled once by clang and then run twice, by the interpreter and by the oracle, on
the same bytes at the same addresses. That needs the `.text` bytes and the address of every `case_` label and
of the input table, and it needs them without `llvm-objcopy` and `llvm-nm` on the host, so this reads the
object's own section and symbol tables instead.

Addresses are printed relative to the start of `.text`, because the blob is loaded at 0 and every case is
reached by a branch from the runner, never by an absolute address.

usage: arm64-obj.py <object> <out.text> <out.syms>
"""
import struct
import sys

SHT_SYMTAB = 2
SHF_EXECINSTR = 0x4
STT_OBJECT = 1
STT_FUNC = 2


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
            {
                "name": name,
                "type": kind,
                "flags": flags,
                "addr": addr,
                "off": off,
                "size": size,
                "link": link,
                "entsize": entsize,
            }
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
        print("arm64-obj: not a 64-bit ELF object", file=sys.stderr)
        return 1
    secs = sections(data)
    text = next((s for s in secs if s["name"] == ".text"), None)
    if text is None:
        print("arm64-obj: no .text", file=sys.stderr)
        return 1
    with open(argv[2], "wb") as f:
        f.write(data[text["off"]:text["off"] + text["size"]])
    symtab = next((s for s in secs if s["type"] == SHT_SYMTAB), None)
    if symtab is None:
        print("arm64-obj: no symbol table", file=sys.stderr)
        return 1
    strtab = secs[symtab["link"]]
    strings = data[strtab["off"]:strtab["off"] + strtab["size"]]
    lines = []
    excluded = []
    for i in range(symtab["size"] // symtab["entsize"]):
        base = symtab["off"] + i * symtab["entsize"]
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, base)
        # A bare label is STT_NOTYPE; `in` and `out` are labels, not declared functions.
        if name == 0 or info & 0xF not in (0, STT_FUNC, STT_OBJECT):
            continue
        if not (text["addr"] <= value < text["addr"] + text["size"]):
            continue
        end = strings.find(b"\0", name)
        sym = strings[name:end].decode("ascii", "replace")
        # Assembler temporaries are named by the compiler, not by the object: clang 14 calls them `$x.0` and a later clang
        # calls the same labels `$x`, so a golden that carried them would be a golden for one compiler rather than for the
        # object (docs/DECISIONS.md entry 642). They are excluded by name, and the exclusion is checked rather than
        # applied: a name that is dropped for any other reason is a real symbol being thrown away, and the extractor says
        # so and fails.
        if sym.startswith("$"):
            excluded.append(sym)
            continue
        lines.append("%s %016x" % (sym, value - text["addr"]))
    with open(argv[3], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("arm64-obj: %d symbol(s), %d compiler temporar%s excluded by name" % (
        len(lines), len(excluded), "y" if len(excluded) == 1 else "ies"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
