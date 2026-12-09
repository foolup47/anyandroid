#!/usr/bin/env python3
"""The oracle for the AArch64 rungs: run each fixture case through Unicorn and print what it left.

Unicorn is QEMU's CPU core as a library, which is the same instruction implementation `qemu-aarch64`
drives. It is used here rather than the `qemu-aarch64` binary because that binary refuses a
hand-written ELF in this environment and runs a linked one, while Unicorn takes the blob the
interpreter takes, at the same addresses, so both sides execute identical bytes with no second
build and no linker on the host.

usage: arm64-oracle.py <blob> <base-hex> <symbols>
prints one line per case: `name <x0> ... <x7> nzcv=<hex>`
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_CODE
from unicorn.arm64_const import (
    UC_ARM64_REG_PC,
    UC_ARM64_REG_LR,
    UC_ARM64_REG_NZCV,
    UC_ARM64_REG_X0,
)

STOP = 0xDEADBEEFDEADBEEF


def main(argv):
    if len(argv) < 4:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    blob = open(argv[1], "rb").read()
    base = int(argv[2], 16)
    symbols = []
    for line in open(argv[3]):
        parts = line.split()
        # `llvm-nm` prints `address type name`; a two-field line is `name address`.
        if len(parts) >= 3:
            symbols.append((parts[2], int(parts[0], 16)))
        elif len(parts) == 2:
            symbols.append((parts[0], int(parts[1], 16)))
    where = dict(symbols)
    if "in" not in where:
        print("arm64: no `in` symbol", file=sys.stderr)
        return 1
    at = where["in"] - base
    if at + 64 > len(blob):
        print("arm64: the input table is outside the blob", file=sys.stderr)
        return 1
    inputs = [int.from_bytes(blob[at + i * 8:at + i * 8 + 8], "little") for i in range(8)]

    size = (len(blob) + 0xFFF) & ~0xFFF
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    uc.mem_map(base, size)
    uc.mem_write(base, blob)

    for name, addr in symbols:
        if not name.startswith("case_"):
            continue
        uc.reg_write(UC_ARM64_REG_PC, addr)
        for i, v in enumerate(inputs):
            uc.reg_write(UC_ARM64_REG_X0 + i, v)
        uc.reg_write(UC_ARM64_REG_LR, STOP)
        # Every case starts from flags zero on both sides, so a case that does not touch the flags reports the
        # zero it started from rather than the flags the case before it left behind.
        uc.reg_write(UC_ARM64_REG_NZCV, 0)
        uc.emu_start(addr, STOP, count=10000)
        regs = [uc.reg_read(UC_ARM64_REG_X0 + i) for i in range(8)]
        raw = uc.reg_read(UC_ARM64_REG_NZCV)
        # Unicorn keeps NZCV packed at bits 31..28; print the four flags as a nibble so the line
        # means the same thing as the interpreter's.
        nzcv = ((raw >> 31) & 1) << 3 | ((raw >> 30) & 1) << 2 | ((raw >> 29) & 1) << 1 | ((raw >> 28) & 1)
        print(name + "".join(" %016x" % r for r in regs) + " nzcv=%x" % nzcv)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
