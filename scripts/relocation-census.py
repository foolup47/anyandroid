#!/usr/bin/env python3
"""What relocations an object carries, where they sit, and what the loader does with each kind (entry 316).

    python3 scripts/relocation-census.py OBJECT [OBJECT...] [--verdict LABEL=LINE ...]

The disposition is never decided here: it is the line `crates/loader/examples/relocation_verdict.rs` printed for that
object, passed in with `--verdict`. A second copy of the kind-to-application mapping in this script would be two rules
over one population, which is the defect class the tree keeps finding.

Two independent readings are compared for the counts, the section walk and the dynamic table, because a reader that
saw only one of them could report a kind the other never saw.

With two objects it prints them side by side and names the kinds the second carries that the first does not: the
fixture is what we emit, the pinned object is what a released APK carries, and the difference is the order of work.
"""

import hashlib
import struct
import sys

SHT_RELA = 4
SHT_REL = 9
SHT_DYNAMIC = 6
DT_NULL, DT_RELA, DT_RELASZ, DT_REL, DT_RELSZ, DT_JMPREL, DT_PLTRELSZ = 0, 7, 8, 17, 18, 23, 2

KINDS = {
    1: "R_X86_64_64",
    6: "R_X86_64_GLOB_DAT",
    7: "R_X86_64_JUMP_SLOT",
    8: "R_X86_64_RELATIVE",
    16: "R_X86_64_DTPMOD64",
    17: "R_X86_64_DTPOFF64",
    18: "R_X86_64_TPOFF64",
    257: "R_AARCH64_ABS64",
    1025: "R_AARCH64_GLOB_DAT",
    1026: "R_AARCH64_JUMP_SLOT",
    1027: "R_AARCH64_RELATIVE",
    1028: "R_AARCH64_TLS_DTPMOD",
    1029: "R_AARCH64_TLS_DTPREL",
    1030: "R_AARCH64_TLS_TPREL",
    1031: "R_AARCH64_TLSDESC",
}


def kind_name(kind):
    return KINDS.get(kind, "kind " + str(kind))


class Elf:
    def __init__(self, data, label):
        if data[:4] != b"\x7fELF":
            raise SystemExit(label + ": not an ELF file")
        if data[4] != 2 or data[5] != 1:
            raise SystemExit(label + ": not ELF64 little-endian")
        self.data = data
        self.label = label
        (self.e_shoff,) = struct.unpack_from("<Q", data, 0x28)
        (self.e_shentsize,) = struct.unpack_from("<H", data, 0x3A)
        (self.e_shnum,) = struct.unpack_from("<H", data, 0x3C)
        (self.e_shstrndx,) = struct.unpack_from("<H", data, 0x3E)
        self.sections = []
        for index in range(self.e_shnum):
            at = self.e_shoff + index * self.e_shentsize
            name, kind, flags, addr, offset, size, link, info, align, entsize = struct.unpack_from(
                "<IIQQQQIIQQ", data, at
            )
            self.sections.append(
                {
                    "index": index,
                    "name_at": name,
                    "type": kind,
                    "offset": offset,
                    "size": size,
                    "link": link,
                    "entsize": entsize,
                }
            )
        names = b""
        if self.e_shstrndx < len(self.sections):
            section = self.sections[self.e_shstrndx]
            names = data[section["offset"] : section["offset"] + section["size"]]
        for section in self.sections:
            end = names.find(b"\0", section["name_at"])
            section["name"] = names[section["name_at"] : end].decode("ascii", "replace")

    def relocations(self):
        """[(section name, kind, symbol index, entry size)] for every entry in a relocation section."""
        found = []
        for section in self.sections:
            if section["type"] not in (SHT_RELA, SHT_REL):
                continue
            size = 24 if section["type"] == SHT_RELA else 16
            count = section["size"] // size
            for index in range(count):
                at = section["offset"] + index * size
                offset, info = struct.unpack_from("<QQ", self.data, at)
                found.append((section["name"], info & 0xFFFFFFFF, info >> 32, offset))
        return found

    def dynamic_counts(self):
        """{tag: value} for the relocation-related dynamic tags, or None when the object has no dynamic table."""
        for section in self.sections:
            if section["type"] != SHT_DYNAMIC:
                continue
            tags = {}
            count = section["size"] // 16
            for index in range(count):
                at = section["offset"] + index * 16
                tag, value = struct.unpack_from("<QQ", self.data, at)
                if tag == DT_NULL:
                    break
                tags[tag] = value
            return tags
        return None


def summarise(path, verdict):
    data = open(path, "rb").read()
    elf = Elf(data, path)
    relocations = elf.relocations()
    by_kind = {}
    for section, kind, symbol, offset in relocations:
        entry = by_kind.setdefault(kind, {"count": 0, "sections": set()})
        entry["count"] += 1
        entry["sections"].add(section)
    print(
        "relocation-census: {} {} bytes sha256 {}".format(
            path, len(data), hashlib.sha256(data).hexdigest()
        )
    )
    for section in elf.sections:
        if section["type"] in (SHT_RELA, SHT_REL):
            size = 24 if section["type"] == SHT_RELA else 16
            print(
                "relocation-census:   section {} ({}) {} entries".format(
                    section["name"],
                    "SHT_RELA" if section["type"] == SHT_RELA else "SHT_REL",
                    section["size"] // size,
                )
            )
    tags = elf.dynamic_counts()
    if tags is None:
        print("relocation-census:   no dynamic table")
    else:
        from_sections = len(relocations)
        from_dynamic = 0
        parts = []
        for name, size_tag, offset_tag in (
            ("DT_RELA", DT_RELASZ, DT_RELA),
            ("DT_REL", DT_RELSZ, DT_REL),
            ("DT_JMPREL", DT_PLTRELSZ, DT_JMPREL),
        ):
            size = tags.get(size_tag, 0)
            offset = tags.get(offset_tag, 0)
            if size and offset:
                from_dynamic += size // (24 if name != "DT_REL" else 16)
                parts.append("{} {} at 0x{:x}".format(name, size // (24 if name != "DT_REL" else 16), offset))
        print(
            "relocation-census:   dynamic table: {}: {}".format(
                ", ".join(parts) or "no relocation tags",
                "agrees with the sections" if from_dynamic == from_sections else "DIFFERENT from the sections",
            )
        )
    for kind in sorted(by_kind):
        entry = by_kind[kind]
        print(
            "relocation-census:   {} {} in {}: {}".format(
                kind_name(kind),
                entry["count"],
                ", ".join(sorted(entry["sections"])),
                verdict,
            )
        )
    return by_kind


def main(argv):
    verdicts = {}
    paths = []
    index = 0
    while index < len(argv):
        if argv[index] == "--verdict":
            index += 1
            label, _, line = argv[index].partition("=")
            verdicts[label] = line
        else:
            paths.append(argv[index])
        index += 1
    if not paths:
        raise SystemExit("usage: relocation-census.py OBJECT [OBJECT...] [--verdict LABEL=LINE ...]")

    summaries = []
    for path in paths:
        line = verdicts.get(path, "")
        if line.startswith("parsed"):
            verdict = "applied (the loader parsed the whole object)"
        elif line.startswith("refused"):
            verdict = "the loader refused this object: " + line
        else:
            verdict = "no verdict was given for this object"
        summaries.append(summarise(path, verdict))

    if len(summaries) > 1:
        first, second = summaries[0], summaries[1]
        only_second = sorted(set(second) - set(first))
        print(
            "relocation-census: kinds in {} that {} does not carry: {}".format(
                paths[1], paths[0], ", ".join(kind_name(k) for k in only_second) or "none"
            )
        )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
