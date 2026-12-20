#!/usr/bin/env python3
"""The oracle for rung B6's hand-written TLSGD fixture.

The resolver is serviced here the way the Rust harness services it: when the program counter reaches the address
the call was relocated to, this reads the two-word index the guest passed in x0, checks the module it names, and
answers with this thread's block plus the offset.

usage: arm64-b6e-tlsgd.py <blob> <base-hex> <symbols> <seed>
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM
from unicorn.arm64_const import (
    UC_ARM64_REG_PC,
    UC_ARM64_REG_LR,
    UC_ARM64_REG_SP,
    UC_ARM64_REG_X0,
    UC_ARM64_REG_TPIDR_EL0,
)

RESOLVER = 0x3000
TPIDR = 0x1000
SP = 0x1800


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
    entry = base + where["tlsgd_probe"]
    stop = base + where["stop_point"]
    size = (max(0x4000, base + len(blob)) + 0xFFF) & ~0xFFF
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    uc.mem_map(0, size)
    uc.mem_write(base, blob)
    uc.reg_write(UC_ARM64_REG_TPIDR_EL0, TPIDR)
    uc.reg_write(UC_ARM64_REG_SP, SP)
    uc.reg_write(UC_ARM64_REG_X0, seed)
    uc.reg_write(UC_ARM64_REG_LR, stop)
    uc.reg_write(UC_ARM64_REG_PC, entry)
    served = 0
    offset_used = 0
    pc = entry
    steps = 0
    while pc != stop:
        steps += 1
        if steps > 100000:
            print("arm64: the run did not return", file=sys.stderr)
            return 1
        if pc == RESOLVER:
            index = uc.reg_read(UC_ARM64_REG_X0)
            module = int.from_bytes(uc.mem_read(index, 8), "little")
            offset = int.from_bytes(uc.mem_read(index + 8, 8), "little")
            if module != 1:
                print("arm64: the resolver was asked for module %d" % module, file=sys.stderr)
                return 1
            offset_used = offset
            uc.reg_write(UC_ARM64_REG_X0, TPIDR + offset)
            pc = uc.reg_read(UC_ARM64_REG_LR)
            uc.reg_write(UC_ARM64_REG_PC, pc)
            served += 1
            continue
        uc.emu_start(pc, stop, count=1)
        pc = uc.reg_read(UC_ARM64_REG_PC)
    var = int.from_bytes(uc.mem_read(TPIDR + offset_used, 8), "little")
    print("probe seed %d resolver %d offset 0x%x ret %016x var %016x"
          % (seed, served, offset_used, uc.reg_read(UC_ARM64_REG_X0), var))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
