#!/usr/bin/env python3
"""Write one hand-made LSDA whose action chain and type table are known by construction.

It exists because the object's own language-specific data does not resolve here (see entry 197): the chain logic
needs a case where the answer is knowable. Everything is absolute, so no base arithmetic is involved.

Layout: header (5 bytes), six call sites of four four-byte fields, one padding byte, five two-byte action entries,
then a three-entry type table of four-byte absolute values, the third of which is null.

usage: synth-lsda.py <out.bin>
"""
import struct
import sys


def build():
    """Six call sites, five action entries and a three-entry type table.

    The actions are chosen to separate the three things an action can mean: a cleanup (filter 0), a catch-all (a
    positive filter whose type table entry is null) and a catch clause naming a type (a positive filter whose entry
    is a type). The last one indexes past the table.
    """
    sites = [
        (0x0000, 0x0010, 0x0000, 0),   # no action at all
        (0x0010, 0x0010, 0x0100, 1),   # action 1 -> filter 2 -> the second type
        (0x0020, 0x0010, 0x0200, 3),   # action 3 -> filter 1 -> the first type
        (0x0030, 0x0010, 0x0300, 5),   # action 5 -> filter 5 -> past the table
        (0x0040, 0x0010, 0x0400, 7),   # action 7 -> filter 0 -> a cleanup
        (0x0050, 0x0010, 0x0500, 9),   # action 9 -> filter 3 -> a null type entry, a catch-all
    ]
    body = bytes([0xFF, 0x03]) + bytes([0x70]) + bytes([0x03]) + bytes([16 * len(sites)])
    for site in sites:
        body += struct.pack("<IIII", *site)
    body += bytes([0x00])          # so that action offsets 1, 3, 5, 7 and 9 land on the five entries
    body += bytes([0x02, 0x00])    # filter 2 -> the second type
    body += bytes([0x01, 0x00])    # filter 1 -> the first type
    body += bytes([0x05, 0x00])    # filter 5, past the three-entry type table
    body += bytes([0x00, 0x00])    # filter 0, a cleanup
    body += bytes([0x03, 0x00])    # filter 3 -> the third entry, which is null
    body += struct.pack("<I", 0x1111) + struct.pack("<I", 0x2222) + struct.pack("<I", 0x0000)
    return body


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    body = build()
    open(argv[1], "wb").write(body)
    print("synth-lsda: wrote %d bytes, five actions from +0x67, type table at +0x70 holding 0x1111, 0x2222 and a null entry" % len(body))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
