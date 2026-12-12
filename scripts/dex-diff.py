#!/usr/bin/env python3
"""Compare the checked-in boot DEX with a rebuilt one, and say what differs (docs/DECISIONS.md entry 306).

    python3 scripts/dex-diff.py CHECKED.hex REBUILT.hex

Both arguments are the hex rendering the build writes; this decodes them before comparing, because a row that
compares the rendering can report a difference in line endings or whitespace as a difference in the artifact.
Exit 0 when the bytes are equal, 1 when they are not - and on a difference it prints the sizes, the first
differing offset, the eight bytes on either side of it in each file, and, when the offset lands in the DEX
header, the header field it falls in. A header difference and a difference in the data section mean different
things: the header carries a checksum and a signature over the rest of the file, so a byte flipped anywhere
moves them too.
"""

import binascii
import sys

# The DEX header, in order, as (offset, size, name). dex-format.html's header_item, and the same table the VM's
# own parser reads; nothing here is derived from a tool's output.
HEADER = [
    (0x00, 8, "magic"),
    (0x08, 4, "checksum"),
    (0x0C, 20, "signature"),
    (0x20, 4, "file_size"),
    (0x24, 4, "header_size"),
    (0x28, 4, "endian_tag"),
    (0x2C, 4, "link_size"),
    (0x30, 4, "link_off"),
    (0x34, 4, "map_off"),
    (0x38, 4, "string_ids_size"),
    (0x3C, 4, "string_ids_off"),
    (0x40, 4, "type_ids_size"),
    (0x44, 4, "type_ids_off"),
    (0x48, 4, "proto_ids_size"),
    (0x4C, 4, "proto_ids_off"),
    (0x50, 4, "field_ids_size"),
    (0x54, 4, "field_ids_off"),
    (0x58, 4, "method_ids_size"),
    (0x5C, 4, "method_ids_off"),
    (0x60, 4, "class_defs_size"),
    (0x64, 4, "class_defs_off"),
    (0x68, 4, "data_size"),
    (0x6C, 4, "data_off"),
]
HEADER_SIZE = 0x70


def decode(path):
    text = open(path, "rb").read()
    # The build writes hexlify's output, so only whitespace can legitimately be between the digits.
    compact = b"".join(text.split())
    if len(compact) % 2:
        raise SystemExit(f"{path}: an odd number of hex digits, so this is not a hex rendering")
    try:
        return binascii.unhexlify(compact)
    except binascii.Error as error:
        raise SystemExit(f"{path}: not hex: {error}")


def field_at(offset):
    for start, size, name in HEADER:
        if start <= offset < start + size:
            return start, size, name
    return None


def u32(data, offset):
    if offset + 4 > len(data):
        return None
    return int.from_bytes(data[offset : offset + 4], "little")


def window(data, offset, radius=8):
    start = max(0, offset - radius)
    end = min(len(data), offset + radius)
    before = data[start:offset].hex()
    at = data[offset : offset + 1].hex() if offset < len(data) else "--"
    after = data[offset + 1 : end].hex()
    return f"0x{start:x}: {before} [{at}] {after}"


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: dex-diff.py CHECKED.hex REBUILT.hex")
    checked_path, rebuilt_path = sys.argv[1], sys.argv[2]
    checked = decode(checked_path)
    rebuilt = decode(rebuilt_path)
    print(f"dex-diff: checked-in {len(checked)} bytes sha256 {__import__('hashlib').sha256(checked).hexdigest()}")
    print(f"dex-diff: rebuilt    {len(rebuilt)} bytes sha256 {__import__('hashlib').sha256(rebuilt).hexdigest()}")
    if checked == rebuilt:
        print("dex-diff: the two files are the same bytes")
        return 0

    common = min(len(checked), len(rebuilt))
    offset = next((i for i in range(common) if checked[i] != rebuilt[i]), common)
    print(f"dex-diff: first difference at offset 0x{offset:x} ({offset}) of {common} compared bytes")
    if offset == common:
        print("dex-diff: one file is a prefix of the other; the difference is its length")
    print(f"dex-diff: checked  {window(checked, offset)}")
    print(f"dex-diff: rebuilt  {window(rebuilt, offset)}")

    field = field_at(offset)
    if field is not None and offset < HEADER_SIZE:
        start, size, name = field
        print(f"dex-diff: the difference is in the header, in the {name} field (offset 0x{start:x}, {size} bytes)")
        if size == 4:
            was, now = u32(checked, start), u32(rebuilt, start)
            print(f"dex-diff: {name} was {was} (0x{was:x}) and is {now} (0x{now:x})")
        elif size == 8:
            print(f"dex-diff: {name} was {checked[start:start + size]!r} and is {rebuilt[start:start + size]!r}")
        else:
            print(f"dex-diff: {name} was {checked[start:start + size].hex()} and is {rebuilt[start:start + size].hex()}")
        if name in ("file_size", "header_size", "map_off", "data_off", "data_size"):
            print("dex-diff: this field describes the file's own layout, so the rebuild laid the file out differently")
        if name == "checksum":
            print("dex-diff: the checksum is an Adler-32 over everything after it, so a difference here without one in the data means the checksum was computed differently, not that the payload changed")
        if name == "signature":
            print("dex-diff: the signature is a SHA-1 over everything after it, so the same reading applies as for the checksum")
        if name == "magic":
            print("dex-diff: the magic carries the dex version, so a difference here is a different dex format")
    else:
        print(f"dex-diff: the difference is past the {HEADER_SIZE}-byte header, in the file's data")
    differing = sum(1 for i in range(common) if checked[i] != rebuilt[i])
    print(f"dex-diff: {differing} differing byte(s) in the {common} bytes both files have")
    return 1


if __name__ == "__main__":
    sys.exit(main())
