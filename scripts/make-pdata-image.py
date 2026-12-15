#!/usr/bin/env python3
"""Build a minimal PE image with a .pdata exception directory, so the decoder has a positive path on a host with no MSVC.

Two images are written: one whose entries are valid, and one whose prologue is longer than the function it belongs to, so
the validator has something to reject (docs/DECISIONS.md entry 438).
"""
import struct
import sys

OPTIONAL = 240
DOS = 0x40
SECTION_TABLE = DOS + 4 + 20 + OPTIONAL
SECTION_DATA = 0x200
UNWIND = 0x300


def chain_of(links):
    """An image whose first entry chains `links` times, ending at a normal entry.

    Used to hold the reader's depth limit from both sides: a chain of exactly the limit must be followed to its end, and
    one link deeper must be refused by the limit's own sentence (docs/DECISIONS.md entry 451).
    """
    entries = []
    for index in range(links):
        begin = 0x2000 + index * 0x10
        end = begin + 0x10
        unwind = 0x1100 + index * 0x20
        nxt = 0x1100 + (index + 1) * 0x20
        triple = [0x2000 + (index + 1) * 0x10 & 0xFFFF, 0, end + 0x10 & 0xFFFF, 0, nxt & 0xFFFF, 0]
        entries.append((begin, end, unwind, (0x21, 0x10, 1, 0x00, [0x0202] + triple)))
    begin = 0x2000 + links * 0x10
    entries.append((begin, begin + 0x10, 0x1100 + links * 0x20, (0x01, 0x10, 1, 0x00, [0x0202])))
    return entries


def build(path, entries, size=0x800):
    data = bytearray(size)
    data[0:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, DOS)
    data[DOS:DOS + 4] = b"PE\0\0"
    coff = DOS + 4
    struct.pack_into("<HHIIIHH", data, coff, 0x8664, 1, 0, 0, 0, OPTIONAL, 0x22)
    optional = coff + 20
    struct.pack_into("<H", data, optional, 0x20B)
    struct.pack_into("<I", data, optional + 108, 16)  # NumberOfRvaAndSizes
    struct.pack_into("<II", data, optional + 112 + 3 * 8, 0x1000, len(entries) * 12)
    section = SECTION_TABLE
    data[section:section + 8] = b".rdata\0\0"
    struct.pack_into("<IIII", data, section + 8, size, 0x1000, size, SECTION_DATA)
    for index, (begin, end, unwind, header) in enumerate(entries):
        struct.pack_into("<III", data, SECTION_DATA + index * 12, begin, end, unwind)
        at = UNWIND + (unwind - 0x1100)
        data[at] = header[0]
        data[at + 1] = header[1]
        data[at + 2] = header[2]
        data[at + 3] = header[3]
        for code_index, code in enumerate(header[4]):
            struct.pack_into("<H", data, at + 4 + code_index * 2, code)
    open(path, "wb").write(bytes(data))


good = [
    (0x2000, 0x2030, 0x1100, (0x01, 0x20, 2, 0x00, [0x0A03, 0x0402])),
    (0x2100, 0x2140, 0x1110, (0x01, 0x10, 1, 0x05, [0x0202])),
]
bad = [(0x2000, 0x200A, 0x1100, (0x01, 200, 1, 0x00, [0x0202]))]
# A version the reader has never seen, and a code array that runs past the end of the image, so each rule the validator
# states has an image that fails it (docs/DECISIONS.md entry 440).
bad_version = [(0x2000, 0x2030, 0x1100, (0x03, 0x10, 1, 0x00, [0x0202]))]
bad_codes = [(0x2000, 0x2030, 0x1100, (0x01, 0x10, 200, 0x00, [0x0202]))]
# A code whose offset lies past the prologue it claims to be part of, and a code array whose offsets ascend rather than
# descend: the semantic rule, which is the one that would have caught entry 437's decode (docs/DECISIONS.md entries 440
# and 443). The offset rule is `offset <= prolog`; adding the allocation's size to its offset, which was the first form,
# rejects ordinary code such as `sub rsp,0x18` at offset 4 in a 4-byte prologue.
bad_offset = [(0x2000, 0x2030, 0x1100, (0x01, 0x10, 1, 0x00, [0x0230]))]
bad_order = [(0x2000, 0x2030, 0x1100, (0x01, 0x20, 2, 0x00, [0x0202, 0x0203]))]
# An entry whose second slot is data, not a code: SAVE_NONVOL at offset 7 with slot 0x28. Read as a code that slot is an
# offset of 40 after 7, which ascends and fails the descending rule; consumed as data the entry decodes
# (docs/DECISIONS.md entry 446).
save = [(0x2000, 0x2030, 0x1100, (0x01, 0x30, 2, 0x00, [0x3407, 0x0028]))]
# Two distinct codes at the same prologue offset, which the Windows table contains: 0x340a and 0x240a are SAVE_NONVOL of
# rbx and rdx, both at offset 10, each with its own data slot. Equality is legal, so this entry must decode
# (docs/DECISIONS.md entry 449).
equal = [(0x2000, 0x2030, 0x1100, (0x01, 0x20, 4, 0x00, [0x340A, 0x0002, 0x240A, 0x0003]))]
# A chained entry and the entry it names. Entry 0 carries UNW_FLAG_CHAININFO (version 1, flags 4), one code, then the
# RUNTIME_FUNCTION triple of entry 1: begin 0x2100, end 0x2140, unwind 0x1110. The reader must follow it
# (docs/DECISIONS.md entry 450).
chain = [
    (0x2000, 0x2010, 0x1100, (0x21, 0x10, 1, 0x00, [0x0202, 0x2100, 0x0000, 0x2140, 0x0000, 0x1140, 0x0000])),
    (0x2100, 0x2140, 0x1140, (0x01, 0x10, 1, 0x00, [0x0202])),
]
# A chain that names itself: the reader must refuse the cycle by name rather than follow it forever.
cycle = [
    (0x2000, 0x2010, 0x1100, (0x21, 0x10, 1, 0x00, [0x0202, 0x2000, 0x0000, 0x2010, 0x0000, 0x1100, 0x0000])),
]
build(sys.argv[1] + "/synthetic-pdata.exe", good)
build(sys.argv[1] + "/synthetic-pdata-bad.exe", bad)
build(sys.argv[1] + "/synthetic-pdata-bad-version.exe", bad_version)
# A small image on purpose: 200 codes need 400 bytes, which fits a 0x800-byte image and runs past a 0x400-byte one
build(sys.argv[1] + "/synthetic-pdata-bad-codes.exe", bad_codes, size=0x400)
build(sys.argv[1] + "/synthetic-pdata-bad-offset.exe", bad_offset)
build(sys.argv[1] + "/synthetic-pdata-bad-order.exe", bad_order)
build(sys.argv[1] + "/synthetic-pdata-save.exe", save)
build(sys.argv[1] + "/synthetic-pdata-equal.exe", equal)
build(sys.argv[1] + "/synthetic-pdata-chain.exe", chain)
build(sys.argv[1] + "/synthetic-pdata-cycle.exe", cycle)
build(sys.argv[1] + "/synthetic-pdata-chain8.exe", chain_of(8))
build(sys.argv[1] + "/synthetic-pdata-chain9.exe", chain_of(9))
print(
    "wrote synthetic-pdata.exe, synthetic-pdata-bad.exe, synthetic-pdata-bad-version.exe, "
    "synthetic-pdata-bad-codes.exe, synthetic-pdata-bad-offset.exe, synthetic-pdata-bad-order.exe and "
    "synthetic-pdata-save.exe, synthetic-pdata-equal.exe, synthetic-pdata-chain.exe and "
    "synthetic-pdata-cycle.exe, synthetic-pdata-chain8.exe and synthetic-pdata-chain9.exe"
)
