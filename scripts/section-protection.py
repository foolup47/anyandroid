#!/usr/bin/env python3
"""What an image asks for at an address, and what this loader would give it.

Why this exists: four Windows rows fault with our shim writing into a page it committed read-only, and a page's protection
comes from the image's own headers. The question a reader has to answer is whether we assigned read-only where the image
asked writable, or the image asked read-only and the write came from somewhere else. That is one comparison, and it was
being made by hand from a fault line and a map (docs/DECISIONS.md entry 847).

What it prints, for each address: the program-header segment that covers it with the protection this loader commits for
that segment (the same rule as `prot_from_flags` in crates/native/src/lib.rs), and the section that covers it with its own
flags. For a PE image the segment side is the section table's Characteristics, which is what a Windows loader would map.

usage: section-protection.py <image> <address>...   (addresses are module-relative, in hex or decimal)
"""
import struct
import sys

PF_X, PF_W, PF_R = 1, 2, 4
SHF_WRITE, SHF_ALLOC, SHF_EXECINSTR = 1, 2, 4
PROT_READ, PROT_WRITE, PROT_EXEC = 1, 2, 4


def prot_from_flags(flags):
    """The rule the loader uses, kept here as one expression so a change to one side is a change a reader can see."""
    prot = 0
    if flags & PF_R:
        prot |= PROT_READ
    if flags & PF_W:
        prot |= PROT_WRITE
    if flags & PF_X:
        prot |= PROT_EXEC
    return prot


def protection_name(prot):
    names = []
    if prot & PROT_READ:
        names.append("R")
    if prot & PROT_WRITE:
        names.append("W")
    if prot & PROT_EXEC:
        names.append("X")
    return "".join(names) or "none"


def elf_report(data, address):
    e_phoff, = struct.unpack_from("<Q", data, 0x20)
    e_phentsize, = struct.unpack_from("<H", data, 0x36)
    e_phnum, = struct.unpack_from("<H", data, 0x38)
    e_shoff, = struct.unpack_from("<Q", data, 0x28)
    e_shentsize, = struct.unpack_from("<H", data, 0x3A)
    e_shnum, = struct.unpack_from("<H", data, 0x3C)
    e_shstrndx, = struct.unpack_from("<H", data, 0x3E)
    segment = None
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, p_flags = struct.unpack_from("<II", data, off)
        p_offset, p_vaddr, p_paddr, p_filesz, p_memsz, p_align = struct.unpack_from(
            "<QQQQQQ", data, off + 8
        )
        if p_type == 1 and p_vaddr <= address < p_vaddr + p_memsz:
            segment = (i, p_vaddr, p_memsz, p_flags, prot_from_flags(p_flags))
    section = None
    if e_shnum:
        shstr_off, shstr_size = struct.unpack_from(
            "<QQ", data, e_shoff + e_shstrndx * e_shentsize + 0x18
        )
        for i in range(e_shnum):
            off = e_shoff + i * e_shentsize
            sh_name, sh_type = struct.unpack_from("<II", data, off)
            sh_flags, sh_addr, sh_offset, sh_size = struct.unpack_from("<QQQQ", data, off + 8)
            # Only a section that is allocated and placed can cover an address: a debug section has no address and a size
            # that covers the whole file, and taking it as the covering section made this instrument name .debug_str for
            # every address it was given (docs/DECISIONS.md entry 847).
            if sh_size and sh_addr and (sh_flags & SHF_ALLOC) and sh_addr <= address < sh_addr + sh_size:
                start = shstr_off + sh_name
                end = data.index(b"\0", start)
                section = (data[start:end].decode(), sh_addr, sh_size, sh_flags)
    return segment, section


def pe_report(data, address):
    e_lfanew, = struct.unpack_from("<I", data, 0x3C)
    section_count, = struct.unpack_from("<H", data, e_lfanew + 6)
    optional_size, = struct.unpack_from("<H", data, e_lfanew + 20)
    table = e_lfanew + 24 + optional_size
    section = None
    for i in range(section_count):
        off = table + i * 40
        name = data[off : off + 8].rstrip(b"\0").decode(errors="replace")
        virtual_size, virtual_address, raw_size = struct.unpack_from("<III", data, off + 8)
        characteristics, = struct.unpack_from("<I", data, off + 36)
        size = max(virtual_size, raw_size)
        if virtual_address <= address < virtual_address + size:
            writable = bool(characteristics & 0x80000000)
            executable = bool(characteristics & 0x20000000)
            prot = PROT_READ | (PROT_WRITE if writable else 0) | (PROT_EXEC if executable else 0)
            section = (name, virtual_address, size, characteristics, prot)
    return section


def main(argv):
    if len(argv) < 3:
        print("usage: section-protection.py <image> <address>...", file=sys.stderr)
        return 2
    path, addresses = argv[1], argv[2:]
    data = open(path, "rb").read()
    if data[:4] == b"\x7fELF":
        kind = "ELF"
    elif data[:2] == b"MZ":
        kind = "PE"
    else:
        print("section protection: %s is neither ELF nor PE" % path, file=sys.stderr)
        return 2
    status = 0
    for text in addresses:
        address = int(text, 0)
        if kind == "ELF":
            segment, section = elf_report(data, address)
            if segment is None:
                print("section protection: %s + %#x: no segment covers it" % (path, address))
                status = 1
                continue
            index, vaddr, memsz, flags, prot = segment
            print(
                "section protection: %s + %#x: segment %d covers %#x..%#x with flags %#x, so this loader commits %s"
                % (path, address, index, vaddr, vaddr + memsz, flags, protection_name(prot))
            )
            if section is None:
                print("section protection: %s + %#x: no section covers it" % (path, address))
                continue
            name, sh_addr, sh_size, sh_flags = section
            writable = bool(sh_flags & SHF_WRITE)
            print(
                "section protection: %s + %#x: section %s covers %#x..%#x with flags %#x, and it is %s"
                % (
                    path,
                    address,
                    name,
                    sh_addr,
                    sh_addr + sh_size,
                    sh_flags,
                    "writable" if writable else "not writable",
                )
            )
            raw = data[address : address + 8]
            print(
                "section protection: %s + %#x: the bytes there are %s"
                % (path, address, raw.hex() or "nothing, the address is past the file's bytes")
            )
            if writable and not (prot & PROT_WRITE):
                print(
                    "section protection: DISAGREEMENT at %s + %#x: the image's section is writable and this loader commits %s, so a write there faults on our mapping rather than on the guest's own request"
                    % (path, address, protection_name(prot))
                )
                status = 1
        else:
            section = pe_report(data, address)
            if section is None:
                print("section protection: %s + %#x: no section covers it" % (path, address))
                status = 1
                continue
            name, vaddr, size, characteristics, prot = section
            print(
                "section protection: %s + %#x: section %s covers %#x..%#x with characteristics %#x, so a Windows loader maps it %s"
                % (path, address, name, vaddr, vaddr + size, characteristics, protection_name(prot))
            )
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv))
