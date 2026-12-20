#!/usr/bin/env python3
"""The oracle for rung B6's variadic fixture: run one compiled function with one argument, report x0.

usage: arm64-b6f-varargs.py <blob> <base-hex> <symbols> <seed>
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM
from unicorn.arm64_const import UC_ARM64_REG_PC, UC_ARM64_REG_LR, UC_ARM64_REG_SP, UC_ARM64_REG_X0


def main(argv):
    if len(argv) < 5:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    blob = open(argv[1], "rb").read()
    base = int(argv[2], 16)
    where = {}
    for line in open(argv[3], encoding="utf-8"):
        parts = line.split()
        if len(parts) >= 3:
            where[parts[2]] = int(parts[0], 16)
        elif len(parts) == 2:
            where[parts[0]] = int(parts[1], 16)
    seed = int(argv[4])
    entry = base + where["probe"]
    stop = base + where["stop_point"]
    if stop == 0:
        print("arm64: the stop label is at address 0, so the run could not start", file=sys.stderr)
        return 1
    size = (max(0x4000, base + len(blob)) + 0xFFF) & ~0xFFF
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    uc.mem_map(0, size)
    uc.mem_write(base, blob)
    uc.reg_write(UC_ARM64_REG_X0, seed)
    uc.reg_write(UC_ARM64_REG_SP, 0x3000)
    uc.reg_write(UC_ARM64_REG_LR, stop)
    uc.reg_write(UC_ARM64_REG_PC, entry)
    uc.emu_start(entry, stop, count=100000)
    print("probe seed %d ret %016x" % (seed, uc.reg_read(UC_ARM64_REG_X0)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
