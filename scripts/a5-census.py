#!/usr/bin/env python3
"""Re-derive A5's symbol census from the pinned objects and compare it with what the document claims.

    scripts/a5-census.py <apk> <doc>

Why: `docs/NATIVE_SHIM_SPIKE.md` says the two x86_64 objects import 818 unique names - 758 from `libluanti.so`, 161 from
`libc++_shared.so`, 101 of them shared - and those numbers are what A5's steps 2 and 3 stand on. A count written in prose
is a claim like any other, so this reads the same objects the document names, takes every undefined dynamic symbol, and
compares (docs/DECISIONS.md entry 484).
"""
import hashlib
import re
import struct
import sys
import zipfile


def undefined_names(blob: bytes) -> set:
    """Every undefined name in an ELF64 object's dynamic symbol table."""
    if blob[:4] != b"\x7fELF" or blob[4] != 2:
        raise SystemExit("a5 census: the object is not an ELF64 file")
    e_shoff = struct.unpack_from("<Q", blob, 0x28)[0]
    e_shentsize = struct.unpack_from("<H", blob, 0x3A)[0]
    e_shnum = struct.unpack_from("<H", blob, 0x3C)[0]
    names = set()
    for index in range(e_shnum):
        at = e_shoff + index * e_shentsize
        sh_type = struct.unpack_from("<I", blob, at + 4)[0]
        if sh_type != 11:  # SHT_DYNSYM
            continue
        sh_offset = struct.unpack_from("<Q", blob, at + 0x18)[0]
        sh_size = struct.unpack_from("<Q", blob, at + 0x20)[0]
        sh_link = struct.unpack_from("<I", blob, at + 0x28)[0]
        sh_entsize = struct.unpack_from("<Q", blob, at + 0x38)[0] or 24
        str_at = e_shoff + sh_link * e_shentsize
        str_off = struct.unpack_from("<Q", blob, str_at + 0x18)[0]
        str_size = struct.unpack_from("<Q", blob, str_at + 0x20)[0]
        table = blob[str_off : str_off + str_size]
        for entry in range(sh_offset, sh_offset + sh_size, sh_entsize):
            st_name, _, _, st_shndx = struct.unpack_from("<IBBH", blob, entry)
            if st_shndx != 0 or st_name == 0:
                continue
            end = table.find(b"\0", st_name)
            names.add(table[st_name:end].decode("utf-8", "replace"))
    return names


def main() -> int:
    apk, doc = sys.argv[1], sys.argv[2]
    text = open(doc, encoding="utf-8").read()
    with zipfile.ZipFile(apk) as archive:
        luanti = undefined_names(archive.read("lib/x86_64/libluanti.so"))
        libcxx = undefined_names(archive.read("lib/x86_64/libc++_shared.so"))
    both = luanti | libcxx
    print(f"a5 census: lib/x86_64/libluanti.so imports {len(luanti)} unique names")
    print(f"a5 census: lib/x86_64/libc++_shared.so imports {len(libcxx)} unique names")
    print(f"a5 census: together {len(both)} unique names, {len(luanti & libcxx)} of them in both")
    failures = 0
    claim = re.search(
        r"census over both libraries is (\d+) unique names \((\d+) from `libluanti\.so`, (\d+) from\s+`libc\+\+_shared\.so`, (\d+) of them shared\)",
        text,
    )
    if not claim:
        print("a5 census: the document states no census sentence this script can read, so nothing was compared")
        return 2
    want = tuple(int(x) for x in claim.groups())
    have = (len(both), len(luanti), len(libcxx), len(luanti & libcxx))
    if want == have:
        print(f"a5 census: the document's numbers {want} are the ones the objects give")
    else:
        print(f"a5 census: the document says {want} (unique, libluanti, libc++_shared, shared) and the objects give {have}")
        failures += 1
    print(f"a5 census: {len(both)} names, sha256 of the sorted list {hashlib.sha256(chr(10).join(sorted(both)).encode()).hexdigest()}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
