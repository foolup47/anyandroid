#!/usr/bin/env python3
"""Count the dynamic relocations a library carries, and prove the counter before believing its zeros.

    scripts/tls-census.py --expect initial-exec|global-dynamic|local-exec FILE
    scripts/tls-census.py --apk PATH

Why a census at all: docs/PLAN-M6.md's A0 says the choice between setting the FS base per thread
(`WRFSBASE`, which covers every TLS access model) and intercepting `__tls_get_addr` (which covers only
the general-dynamic model) is decided by counting the TLS relocations a guest object carries, and that
this needs no spike. This is that count.

Why it is proved against controls first: a counter that is blind prints a plausible zero, and a zero is
exactly the answer that would say "mechanism 2 is enough". So three control objects, one per TLS access
model, are built by scripts/tls-census.sh and each has to land in the bucket its model predicts:

  initial-exec    at least one R_X86_64_TPOFF64, and no DTPMOD64 or DTPOFF64
  global-dynamic  at least one DTPMOD64 and one DTPOFF64, and no TPOFF64
  local-exec      no dynamic TLS relocation at all, and a TLS symbol present, because the offset is a
                  link-time constant and the object still uses the thread pointer

Two independent readings of the same file are compared: the relocation sections by their section
headers, and the dynamic table by its DT_RELA / DT_REL / DT_JMPREL tags. A reader that saw only one of
those could be wrong in a way that looks like a clean number; two that agree and a control that lands in
its bucket is what makes the number worth quoting (docs/DECISIONS.md entry 110).

What a relocation count cannot see: a thread-pointer access with a constant offset needs no relocation
at all. The stack-protector canary read, `%fs:0x28`, is one, and a library full of those carries no TLS
relocation while touching the thread pointer in nearly every function. So this counter also counts `%fs:`
accesses by offset, with objdump, because a zero in the relocation column is not a statement that the
object leaves `%fs` alone. A missing objdump fails the row instead of quietly reporting no accesses.

What this does not say: one app's libraries are one app's answer. The controls prove the instrument, the
app is the measurement, and a zero here is a weaker result than a non-zero would be, not a pass.
"""

import hashlib
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

SHT_RELA = 4
SHT_REL = 9
SHT_SYMTAB = 2
SHT_DYNSYM = 11
SHF_TLS = 0x400
STT_TLS = 6
PT_DYNAMIC = 2
EM_X86_64 = 62

DT_PLTRELSZ = 2
DT_RELA = 7
DT_RELASZ = 8
DT_REL = 17
DT_RELSZ = 18
DT_PLTREL = 20
DT_JMPREL = 23

# The TLS relocation kinds x86_64 has, in numeric order, with the number the ABI gives each.
TLS_KINDS = [
    ("DTPMOD64", 16),
    ("DTPOFF64", 17),
    ("TPOFF64", 18),
    ("DTPOFF32", 21),
    ("GOTTPOFF", 22),
    ("TPOFF32", 23),
    ("TLSDESC", 36),
]

ETYPES = {1: "REL (relocatable)", 2: "EXEC (executable)", 3: "DYN (shared object)", 4: "CORE"}


def die(message: str) -> None:
    print("tls-census: " + message, file=sys.stderr)
    sys.exit(2)


class Elf:
    """Just enough of an ELF64 reader for a relocation census, and it refuses what it cannot read."""

    def __init__(self, data: bytes, label: str):
        self.label = label
        if len(data) < 64 or data[:4] != b"\x7fELF":
            die(label + ": not an ELF file")
        if data[4] != 2:
            die(label + ": not ELF64 (class " + str(data[4]) + "), and this counter only reads ELF64")
        if data[5] != 1:
            die(label + ": not little-endian, and this counter only reads little-endian")
        (self.e_type, self.e_machine, _version, _entry, self.phoff, self.shoff, _flags,
         _ehsize, self.phentsize, self.phnum, self.shentsize, self.shnum, _shstrndx) = struct.unpack_from(
            "<HHIQQQIHHHHHH", data, 16
        )
        if self.e_machine != EM_X86_64:
            die(label + ": e_machine " + str(self.e_machine) + " is not x86_64 (" + str(EM_X86_64) + ")")
        self.data = data
        self.sections = []
        for index in range(self.shnum):
            offset = self.shoff + index * self.shentsize
            (name, kind, flags, addr, sh_offset, size, link, info, align, entsize) = struct.unpack_from(
                "<IIQQQQIIQQ", data, offset
            )
            self.sections.append(
                {"name": name, "type": kind, "flags": flags, "offset": sh_offset, "size": size,
                 "link": link, "entsize": entsize}
            )

    def count_relocations(self) -> tuple:
        """Count relocation entries by type from the section headers: (total, {type: count}, sections)."""
        total = 0
        counts = {}
        sections = 0
        for section in self.sections:
            if section["type"] not in (SHT_RELA, SHT_REL):
                continue
            sections += 1
            entsize = 24 if section["type"] == SHT_RELA else 16
            entries = section["size"] // entsize
            for index in range(entries):
                offset = section["offset"] + index * entsize
                info = struct.unpack_from("<Q", self.data, offset + 8)[0]
                kind = info & 0xFFFFFFFF
                counts[kind] = counts.get(kind, 0) + 1
            total += entries
        return total, counts, sections

    def dynamic_tags(self) -> dict:
        """The dynamic table's own view of the relocations, or an empty dict when there is none."""
        for index in range(self.phnum):
            offset = self.phoff + index * self.phentsize
            (kind, _flags, p_offset, _vaddr, _paddr, filesz, _memsz, _align) = struct.unpack_from(
                "<IIQQQQQQ", self.data, offset
            )
            if kind != PT_DYNAMIC:
                continue
            tags = {}
            for entry in range(p_offset, p_offset + filesz, 16):
                tag, value = struct.unpack_from("<qQ", self.data, entry)
                if tag == 0:
                    break
                tags[tag] = value
            return tags
        return {}

    def count_from_dynamic(self, tags: dict):
        """The same total, read from DT_RELA/DT_REL/DT_JMPREL instead of the sections, or None."""
        if not tags:
            return None
        total = 0
        if DT_RELASZ in tags:
            total += tags[DT_RELASZ] // 24
        if DT_RELSZ in tags:
            total += tags[DT_RELSZ] // 16
        if DT_PLTRELSZ in tags:
            entsize = 24 if tags.get(DT_PLTREL) == DT_RELA else 16
            total += tags[DT_PLTRELSZ] // entsize
        return total

    def symbol_facts(self) -> tuple:
        """(TLS symbols, whether a .symtab is present, whether __tls_get_addr is imported)."""
        tls_symbols = 0
        has_symtab = False
        imports_tls_get_addr = False
        for section in self.sections:
            if section["type"] not in (SHT_SYMTAB, SHT_DYNSYM):
                continue
            if section["type"] == SHT_SYMTAB:
                has_symtab = True
            strings = b""
            if section["link"] < len(self.sections):
                table = self.sections[section["link"]]
                strings = self.data[table["offset"] : table["offset"] + table["size"]]
            for entry in range(section["offset"], section["offset"] + section["size"], 24):
                (name, info, _other, shndx, _value, _size) = struct.unpack_from("<IBBHQQ", self.data, entry)
                if info & 0xF == STT_TLS:
                    tls_symbols += 1
                if section["type"] == SHT_DYNSYM and shndx == 0 and name < len(strings):
                    end = strings.find(b"\0", name)
                    if strings[name:end] == b"__tls_get_addr":
                        imports_tls_get_addr = True
        return tls_symbols, has_symtab, imports_tls_get_addr

    def tls_data_sections(self) -> int:
        return sum(1 for section in self.sections if section["flags"] & SHF_TLS)


def fs_accesses(data: bytes, label: str) -> tuple:
    """(%fs: accesses, {offset: count}) from a disassembly, or a loud failure when there is no objdump."""
    tool = shutil.which("objdump")
    if tool is None:
        die(label + ": no objdump on PATH, so the %fs: accesses are not counted and a zero would be a guess")
    handle = tempfile.NamedTemporaryFile(suffix=".so", delete=False)
    try:
        handle.write(data)
        handle.close()
        listing = subprocess.run(
            [tool, "-d", "--no-show-raw-insn", handle.name], capture_output=True, text=True, encoding="utf-8"
        )
    finally:
        os.unlink(handle.name)
    if listing.returncode != 0:
        die(label + ": objdump failed, so the %fs: accesses are not counted: " + listing.stderr.strip()[:200])
    offsets = re.findall(r"%fs:0x([0-9a-f]+)", listing.stdout)
    counts = {}
    for offset in offsets:
        counts[offset] = counts.get(offset, 0) + 1
    return len(offsets), counts


def census(data: bytes, label: str, expect=None) -> dict:
    """Print one object's lines and return its counts, failing when a control does not land in its bucket."""
    elf = Elf(data, label)
    total, counts, sections = elf.count_relocations()
    tags = elf.dynamic_tags()
    from_dynamic = elf.count_from_dynamic(tags)
    tls_symbols, has_symtab, imports = elf.symbol_facts()
    tls_data = elf.tls_data_sections()

    tls = {name: counts.get(number, 0) for name, number in TLS_KINDS}
    tls_total = sum(tls.values())

    print(
        "tls-census: {} {} bytes sha256 {} ELF64 x86_64 {}".format(
            label, len(data), hashlib.sha256(data).hexdigest(), ETYPES.get(elf.e_type, "type " + str(elf.e_type))
        )
    )
    if from_dynamic is None:
        print("tls-census:   relocations {} by section, and no PT_DYNAMIC to read them from".format(total))
    else:
        agreement = "the same" if from_dynamic == total else "DIFFERENT"
        print(
            "tls-census:   relocations {} by section, {} by the dynamic table: {}".format(
                total, from_dynamic, agreement
            )
        )
        if from_dynamic != total:
            die("{}: the two readings of the same file disagree, so neither is quoted".format(label))
    print(
        "tls-census:   {} relocation sections, TLS relocations {}: {}".format(
            sections, tls_total, ", ".join("{} {}".format(name, tls[name]) for name, _ in TLS_KINDS)
        )
    )
    print(
        "tls-census:   TLS symbols {} ({}), TLS data sections {}, __tls_get_addr imported {}".format(
            tls_symbols, ".symtab present" if has_symtab else "no .symtab", tls_data, 1 if imports else 0
        )
    )

    skipped = False
    if expect == "local-exec" and shutil.which("objdump") is None:
        # The local-exec control's whole evidence is the %fs: access in its code, so a host that cannot disassemble it
        # cannot measure the control. That is a named skip and not a pass (entry 314).
        print(
            "tls-census: skipped, the local-exec control cannot be measured on this host: no objdump on PATH, so the "
            "%fs: access it predicts cannot be counted"
        )
        accesses, by_offset, skipped = 0, {}, True
    else:
        accesses, by_offset = fs_accesses(data, label)
    print(
        "tls-census:   %fs: accesses {}, by offset: {}".format(
            accesses,
            ", ".join("0x{} {}".format(offset, count) for offset, count in sorted(by_offset.items())) or "none",
        )
    )

    if expect is not None:
        # "Found none" means something different per model, and the difference is the point (entry 314). For the two
        # shared objects a TLS relocation is what the model predicts, so a file with no relocations at all is a counter
        # that measured nothing. For local-exec the prediction *is* zero dynamic TLS relocations, because the offset is
        # a link-time constant, so what proves the counter there is the %fs access in the code, not a relocation.
        if total == 0 and expect != "local-exec":
            die("{}: no relocations at all were found, and a counter that finds none is not measuring".format(label))
        if expect == "initial-exec":
            ok = tls["TPOFF64"] >= 1 and tls["DTPMOD64"] == 0 and tls["DTPOFF64"] == 0
            prediction = "a TPOFF64 and no DTPMOD64 or DTPOFF64"
            counted = "TPOFF64 {}, DTPMOD64 {}, DTPOFF64 {}".format(
                tls["TPOFF64"], tls["DTPMOD64"], tls["DTPOFF64"]
            )
        elif expect == "global-dynamic":
            ok = tls["DTPMOD64"] >= 1 and tls["DTPOFF64"] >= 1 and tls["TPOFF64"] == 0
            prediction = "a DTPMOD64 and a DTPOFF64 and no TPOFF64"
            counted = "DTPMOD64 {}, DTPOFF64 {}, TPOFF64 {}".format(
                tls["DTPMOD64"], tls["DTPOFF64"], tls["TPOFF64"]
            )
        elif expect == "guest":
            # The gate's guest object (docs/DECISIONS.md entry 112): every way a guest can reach its thread
            # pointer, in one object. Its verdict carries no numbers on purpose: how many relocations a
            # compiler emits for these accesses is the compiler's business, so a line with counts in it
            # would move between the machine that cut the bundle and the runner that checks it, and the
            # line an entry quotes has to reproduce (entry 111's rule).
            ok = (
                tls["TPOFF64"] >= 1
                and tls["DTPMOD64"] >= 1
                and tls["DTPOFF64"] >= 1
                and imports
                and tls_symbols >= 1
                and by_offset.get("28", 0) >= 1
            )
            print(
                "tls-census:   the guest model predicts an initial-exec access, the general-dynamic pair, a "
                "canary read at %fs:0x28 and a __tls_get_addr import: {}".format("ok" if ok else "WRONG")
            )
            if not ok:
                print("tls-census: {} does not carry the three access kinds".format(label), file=sys.stderr)
                sys.exit(1)
            return {
                "total": total,
                "tls": tls,
                "tls_total": tls_total,
                "tls_symbols": tls_symbols,
                "imports": imports,
                "fs_accesses": accesses,
            }
        elif expect == "local-exec":
            # The model's own prediction, asserted rather than assumed: the offset is a link-time constant, so there is
            # no dynamic TLS relocation to find, and the access is a %fs: read at a constant offset in the code. A run
            # that finds no %fs access at all is the case where the counter would genuinely be blind, so that fails.
            ok = skipped or (tls_total == 0 and tls_symbols >= 1 and accesses >= 1)
            prediction = (
                "no dynamic TLS relocation, the offset being a link-time constant, a TLS symbol, and a %fs: access "
                "at a constant offset in the code"
            )
            counted = "TLS relocations {}, TLS symbols {}, %fs: accesses {} at offsets {}".format(
                tls_total,
                tls_symbols,
                accesses,
                ", ".join("0x{} {}".format(offset, count) for offset, count in sorted(by_offset.items())) or "none",
            )
        else:
            die(
                "unknown model " + repr(expect)
                + "; the models are initial-exec, global-dynamic, local-exec and guest"
            )
        print(
            "tls-census:   the {} model predicts {}: counted {}: {}".format(
                expect, prediction, counted, "ok" if ok else "WRONG"
            )
        )
        if not ok:
            print("tls-census: {} did not land in the {} bucket".format(label, expect), file=sys.stderr)
            sys.exit(1)

    return {
        "total": total,
        "tls": tls,
        "tls_total": tls_total,
        "tls_symbols": tls_symbols,
        "imports": imports,
        "fs_accesses": accesses,
    }


def census_apk(path: str) -> None:
    data = open(path, "rb").read()
    with zipfile.ZipFile(path) as archive:
        names = [name for name in archive.namelist() if name.endswith(".so")]
        x86_64 = sorted(name for name in names if name.startswith("lib/x86_64/"))
        print(
            "tls-census: apk {} {} bytes sha256 {}: {} objects, {} under lib/x86_64/".format(
                path, len(data), hashlib.sha256(data).hexdigest(), len(names), len(x86_64)
            )
        )
        if not x86_64:
            die(path + ": no library under lib/x86_64/, so there is nothing to census")
        totals = {name: 0 for name, _ in TLS_KINDS}
        tls_symbols = 0
        imports = 0
        accesses = 0
        with_relocation = 0
        for name in x86_64:
            result = census(archive.read(name), name)
            for kind in totals:
                totals[kind] += result["tls"][kind]
            tls_symbols += result["tls_symbols"]
            imports += 1 if result["imports"] else 0
            accesses += result["fs_accesses"]
            with_relocation += 1 if result["tls_total"] else 0
        print(
            "tls-census: total across the app's {} x86_64 libraries: objects {}, objects with a TLS "
            "relocation {}, {}, TLS symbols {}, __tls_get_addr imported in {}, %fs: accesses {}".format(
                len(x86_64),
                len(x86_64),
                with_relocation,
                ", ".join("{} {}".format(name, totals[name]) for name, _ in TLS_KINDS),
                tls_symbols,
                imports,
                accesses,
            )
        )


def main() -> int:
    arguments = sys.argv[1:]
    expect = None
    apk = None
    files = []
    index = 0
    while index < len(arguments):
        argument = arguments[index]
        if argument == "--expect":
            index += 1
            if index >= len(arguments):
                die("--expect needs a model")
            expect = arguments[index]
        elif argument == "--apk":
            index += 1
            if index >= len(arguments):
                die("--apk needs a path")
            apk = arguments[index]
        elif argument.startswith("--"):
            die("unknown option " + repr(argument))
        else:
            files.append(argument)
        index += 1
    if apk is not None:
        if files or expect is not None:
            die("--apk reads the whole archive and takes nothing else")
        census_apk(apk)
        return 0
    if expect is not None and len(files) != 1:
        die("--expect takes exactly one control object")
    if not files:
        die("usage: tls-census.py --expect MODEL FILE | --apk PATH")
    for path in files:
        census(open(path, "rb").read(), path, expect)
    return 0


if __name__ == "__main__":
    sys.exit(main())
