#!/usr/bin/env python3
"""A PE with only the two tables the reader reads, built byte by byte (entry 323).

    python3 scripts/make-synthetic-pe.py import IMAGE DLL NAME [NAME ...]
    python3 scripts/make-synthetic-pe.py export IMAGE NAME [NAME ...]

Why a synthetic PE instead of a real Windows binary: the reader has to be shown working, and failing, on a host that has
no Windows toolchain and no PE to read. This builder writes one 0x1000-aligned section holding exactly the import
descriptors, the import name table, the hint/name entries and the strings, or the export directory and its name table, so
the reader's own parse is what is under test and not a compiler's layout. It is not a runnable image and says nothing
about what a real DLL looks like beyond these two directories.
"""

import struct
import sys

SECTION_RVA = 0x1000
SECTION_RAW = 0x200
SECTION_SIZE = 0x400


def build(kind, library, names):
    body = bytearray(SECTION_SIZE)

    def place(offset, payload):
        body[offset:offset + len(payload)] = payload
        return offset + len(payload)

    if kind == "import":
        # Layout: 1 descriptor + terminator, the lookup table, hint/name entries, the DLL name.
        descriptor_at = 0
        lookup_at = 40
        cursor = lookup_at + 8 * (len(names) + 1)
        thunks = []
        for name in names:
            thunks.append(SECTION_RVA + cursor)
            cursor = place(cursor, struct.pack("<H", 0) + name.encode() + b"\0")
            cursor = (cursor + 1) & ~1
        dll_at = cursor
        place(cursor, library.encode() + b"\0")
        struct.pack_into("<IIIII", body, descriptor_at, SECTION_RVA + lookup_at, 0, 0,
                         SECTION_RVA + dll_at, SECTION_RVA + lookup_at)
        for index, thunk in enumerate(thunks):
            struct.pack_into("<Q", body, lookup_at + index * 8, thunk)
    elif kind == "forward":
        # One name whose address-table entry points at a string inside the export directory's own extent, which is what a
        # PE forwarder is: `OTHERDLL.SomeName` rather than an address in this image. The extent is widened to hold the
        # string, because a forwarder is detected by its RVA lying inside it (docs/DECISIONS.md entry 535).
        directory_at = 0
        addresses_at = 40
        names_at = addresses_at + 4
        ordinals_at = names_at + 4
        cursor = ordinals_at + 2
        name_at = cursor
        cursor = place(cursor, names[0].encode() + b"\0")
        target_at = cursor
        cursor = place(cursor, library.encode() + b"\0")
        dll_at = cursor
        place(cursor, "synthetic.dll\0".encode())
        struct.pack_into("<IIHHIIIIIII", body, directory_at,
                         0, 0, 0, 0, SECTION_RVA + dll_at, 1,
                         1, 1, SECTION_RVA + addresses_at,
                         SECTION_RVA + names_at, SECTION_RVA + ordinals_at)
        struct.pack_into("<I", body, names_at, SECTION_RVA + name_at)
        struct.pack_into("<H", body, ordinals_at, 0)
        struct.pack_into("<I", body, addresses_at, SECTION_RVA + target_at)
        pe_extent = target_at + len(library) + 1
    else:
        # Layout: export directory, address table, name pointer table, ordinal table, name strings, DLL name.
        #
        # The ordinal table is a real one - one 16-bit index per name, into the address table - because a reader that answers
        # a name with an address needs it, and a fixture whose ordinal table was the name table made every name look like it
        # had ordinal 4172 (docs/DECISIONS.md entry 529). The Python readers that only list names are unaffected: they read
        # the count and the name pointer table, which are where they always were.
        directory_at = 0
        addresses_at = 40
        names_at = addresses_at + 4 * len(names)
        ordinals_at = names_at + 4 * len(names)
        cursor = ordinals_at + 2 * len(names)
        offsets = []
        for name in names:
            offsets.append(cursor)
            cursor = place(cursor, name.encode() + b"\0")
        dll_at = cursor
        place(cursor, "synthetic.dll\0".encode())
        struct.pack_into("<IIHHIIIIIII", body, directory_at,
                         0, 0, 0, 0, SECTION_RVA + dll_at, 1,
                         len(names), len(names), SECTION_RVA + addresses_at,
                         SECTION_RVA + names_at, SECTION_RVA + ordinals_at)
        for index, offset in enumerate(offsets):
            struct.pack_into("<I", body, names_at + index * 4, SECTION_RVA + offset)
            struct.pack_into("<H", body, ordinals_at + index * 2, index)
            struct.pack_into("<I", body, addresses_at + index * 4, SECTION_RVA + 0x300)

    pe = bytearray(SECTION_RAW)
    pe[0:2] = b"MZ"
    struct.pack_into("<I", pe, 0x3c, 0x80)
    pe[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", pe, 0x84, 0x8664, 1, 0, 0, 0, 0xf0, 0x22)
    optional = 0x98
    struct.pack_into("<H", pe, optional, 0x20b)
    struct.pack_into("<Q", pe, optional + 24, 0x140000000)
    struct.pack_into("<I", pe, optional + 32, 0x1000)
    struct.pack_into("<I", pe, optional + 36, 0x200)
    struct.pack_into("<I", pe, optional + 56, SECTION_RVA + SECTION_SIZE)
    struct.pack_into("<I", pe, optional + 60, SECTION_RAW)
    struct.pack_into("<H", pe, optional + 68, 10)
    directories = optional + 112
    if kind == "import":
        struct.pack_into("<II", pe, directories + 1 * 8, SECTION_RVA, 40)
    else:
        struct.pack_into("<II", pe, directories + 0 * 8, SECTION_RVA, pe_extent if kind == "forward" else 40)
    section = optional + 0xf0
    pe[section:section + 8] = (".data\0\0\0").encode()
    struct.pack_into("<IIII", pe, section + 8, SECTION_SIZE, SECTION_RVA, SECTION_SIZE, SECTION_RAW)
    return bytes(pe) + bytes(body)


def main(argv):
    if len(argv) < 5:
        raise SystemExit("usage: make-synthetic-pe.py import|export IMAGE [DLL] NAME [NAME ...]; forward IMAGE NAME MODULE.Target")
    kind = argv[1]
    path = argv[2]
    if kind == "import":
        library, names = argv[3], argv[4:]
    elif kind == "forward":
        # forward IMAGE NAME TARGET, where TARGET is MODULE.Name
        library, names = argv[4], [argv[3]]
    else:
        library, names = None, argv[3:]
    with open(path, "wb") as handle:
        handle.write(build(kind, library, names))
    print("make-synthetic-pe: %s: %d %s name(s)" % (path, len(names), kind))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
