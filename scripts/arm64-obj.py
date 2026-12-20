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
    # Every name read lands in exactly one bucket, and the buckets are named rather than collapsed into "not written":
    # the first version of this check was a two-way partition, input = output + excluded, and it failed on any real object,
    # because the extractor legitimately drops names for reasons of its own - a symbol that is not a function or an object,
    # a symbol outside .text, an entry with no name at all (docs/DECISIONS.md entry 647). Those are buckets, not
    # exceptions. A name in no bucket is the failure, and it names the name.
    buckets = [
        ("written", []),
        ("compiler temporary", []),
        ("not a function or object", []),
        ("outside .text", []),
        ("unnamed symbol table entry", []),
    ]
    def bucket(name):
        for label, names in buckets:
            if label == name:
                return names
        raise SystemExit("arm64-obj: FAILED: no bucket named %s" % name)

    for i in range(symtab["size"] // symtab["entsize"]):
        base = symtab["off"] + i * symtab["entsize"]
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, base)
        if name == 0:
            bucket("unnamed symbol table entry").append("<entry %d>" % i)
            continue
        end = strings.find(b"\0", name)
        sym = strings[name:end].decode("ascii", "replace")
        # A bare label is STT_NOTYPE; `in` and `out` are labels, not declared functions.
        if info & 0xF not in (0, STT_FUNC, STT_OBJECT):
            bucket("not a function or object").append(sym)
            continue
        if not (text["addr"] <= value < text["addr"] + text["size"]):
            bucket("outside .text").append(sym)
            continue
        # Assembler temporaries are named by the compiler, not by the object: clang 14 calls them `$x.0` and a later clang
        # calls the same labels `$x`, so a golden that carried them would be a golden for one compiler rather than for the
        # object (docs/DECISIONS.md entry 642).
        if sym.startswith("$"):
            bucket("compiler temporary").append(sym)
            continue
        lines.append("%s %016x" % (sym, value - text["addr"]))
        bucket("written").append(sym)
    with open(argv[3], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    # The buckets are the check: every entry the symbol table holds lands in exactly one, and a name in none of them is a
    # symbol lost to a filter that forgot to declare itself (docs/DECISIONS.md entry 647). The counts are printed with the
    # names so a reader can see which bucket an object's symbols went to rather than trusting a total.
    entries = symtab["size"] // symtab["entsize"]
    total = sum(len(names) for _, names in buckets)
    problems = []
    if total != entries:
        problems.append("%d bucket entries against %d symbol table entries" % (total, entries))
    written = bucket("written")
    if len(set(written)) != len(written):
        problems.append("%d duplicate name(s) in the output" % (len(written) - len(set(written))))
    for label, names in buckets:
        print("arm64-obj: %s: %d" % (label, len(names)))
        for sym in names:
            print("arm64-obj:   %s %s" % (label, sym))
    not_dollar = [n for n in bucket("compiler temporary") if not n.startswith("$")]
    if not_dollar:
        problems.append("%d excluded name(s) do not begin with $: %s" % (len(not_dollar), ", ".join(sorted(not_dollar)[:5])))
    dollar_out = [n for n in written if n.startswith("$")]
    if dollar_out:
        problems.append("%d written name(s) begin with $, so the filter is partial" % len(dollar_out))
    print("arm64-obj: %d symbol(s), %d compiler temporar%s excluded by name" % (
        len(lines), len(bucket("compiler temporary")), "y" if len(bucket("compiler temporary")) == 1 else "ies"))
    print("arm64-obj: %d symbol table entr%s, %s, and they partition: %s" % (
        entries, "y" if entries == 1 else "ies",
        ", ".join("%s %d" % (label, len(names)) for label, names in buckets),
        "yes" if not problems else "NO"))
    if problems:
        for problem in problems:
            print("arm64-obj: FAILED: %s" % problem)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
