#!/usr/bin/env python3
"""The oracle for rung B6's thunk fixture: a guest call the host answers by calling back into guest code.

usage: arm64-b6g-thunk.py <blob> <base-hex> <symbols> <seed>
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM
from unicorn.arm64_const import (
    UC_ARM64_REG_PC,
    UC_ARM64_REG_LR,
    UC_ARM64_REG_SP,
    UC_ARM64_REG_X0,
)

CALLBACK_ARG = 100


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
    thunk = base + where["thunk_call"]
    callee = base + where["callee"]
    size = (max(0x4000, base + len(blob)) + 0xFFF) & ~0xFFF
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    uc.mem_map(0, size)
    uc.mem_write(base, blob)
    uc.reg_write(UC_ARM64_REG_SP, 0x3000)
    uc.reg_write(UC_ARM64_REG_X0, seed)
    uc.reg_write(UC_ARM64_REG_LR, stop)
    uc.reg_write(UC_ARM64_REG_PC, entry)
    crossed = 0
    resume = None
    pc = entry
    steps = 0
    while pc != stop:
        steps += 1
        if steps > 100000:
            print("arm64: the run did not return", file=sys.stderr)
            return 1
        if pc == thunk and resume is None:
            crossed += 1
            resume = uc.reg_read(UC_ARM64_REG_LR)
            uc.reg_write(UC_ARM64_REG_X0, CALLBACK_ARG)
            pc = callee
            uc.reg_write(UC_ARM64_REG_PC, pc)
            continue
        if resume is not None and pc == resume:
            resume = None
        uc.emu_start(pc, stop, count=1)
        pc = uc.reg_read(UC_ARM64_REG_PC)
    print("probe seed %d crossed %d ret %016x" % (seed, crossed, uc.reg_read(UC_ARM64_REG_X0)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
