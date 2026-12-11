#!/usr/bin/env python3
"""Wrap a flat code blob in a minimal AArch64 ELF executable, so a fixture that needs no relocation can be run by
the loader example: one PT_LOAD covering the blob at the address given, no sections, no imports.

usage: arm64-flat-elf.py <blob> <load-address-hex> <out>
"""
import struct
import sys

blob = open(sys.argv[1], "rb").read()
base = int(sys.argv[2], 16)
out = sys.argv[3]

ehsize, phentsize, phnum = 64, 56, 2
entry = base
ident = b"\x7fELF" + bytes([2, 1, 1, 0]) + b"\0" * 8
header = ident + struct.pack(
    "<HHIQQQIHHHHHH",
    3,          # e_type = ET_DYN
    183,        # e_machine = AArch64
    1,          # e_version
    entry,      # e_entry
    ehsize,     # e_phoff
    0,          # e_shoff
    0,          # e_flags
    ehsize,     # e_ehsize
    phentsize,  # e_phentsize
    phnum,      # e_phnum
    0, 0, 0,    # e_shentsize, e_shnum, e_shstrndx
)
program = struct.pack(
    "<IIQQQQQQ",
    1,      # p_type = PT_LOAD
    5,      # p_flags = R|X
    0,      # p_offset
    base,   # p_vaddr
    base,   # p_paddr
    len(blob) + 16,
    len(blob) + 16,
    0x1000,
)
dynamic_at = base + len(blob)
program += struct.pack(
    "<IIQQQQQQ",
    2,      # p_type = PT_DYNAMIC
    6,      # p_flags = R|W
    ehsize + phentsize * phnum + len(blob),  # p_offset
    dynamic_at,
    dynamic_at,
    16,
    16,
    8,
)
open(out, "wb").write(header + program + blob + b"\0" * 16)
print("flat elf: %d bytes of code at 0x%x, entry 0x%x, %d bytes total" % (len(blob), base, entry, len(header) + len(program) + len(blob)))
