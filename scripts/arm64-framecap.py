#!/usr/bin/env python3
"""Run a compiled fixture until a chosen program counter and print the registers and stack it had there.

This captures guest state, not a stack we made up: the fixture's own prologues put the values on the stack, and the
capture reads them back while the innermost frame is still live, before its epilogue.

usage: arm64-framecap.py <code-blob> <code-base-hex> <entry-offset-hex> <stop-offset-hex> [<stack-bytes>]
prints `captured pc <hex> sp <hex> fp <hex> lr <hex> x0 <hex>` and one `stack <addr> <value>` line per word.
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_CODE
from unicorn.arm64_const import (
    UC_ARM64_REG_PC, UC_ARM64_REG_LR, UC_ARM64_REG_SP, UC_ARM64_REG_X0, UC_ARM64_REG_X29,
)

STOP = 0xDEADBEEFDEADBEEF
STACK_BASE = 0x00200000
STACK_SIZE = 0x00010000


def main(argv):
    if len(argv) < 5:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    blob = open(argv[1], "rb").read()
    base = int(argv[2], 16)
    entry = base + int(argv[3], 16)
    stop = base + int(argv[4], 16)
    window = int(argv[5]) if len(argv) > 5 else 128
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    uc.mem_map(base & ~0xFFF, (len(blob) + 0xFFF) & ~0xFFF)
    uc.mem_write(base, blob)
    uc.mem_map(STACK_BASE, STACK_SIZE)
    top = STACK_BASE + STACK_SIZE - 0x400   # room for the capture window above the frame it reads
    uc.reg_write(UC_ARM64_REG_SP, top)
    uc.reg_write(UC_ARM64_REG_X29, 0)
    uc.reg_write(UC_ARM64_REG_LR, STOP)
    uc.reg_write(UC_ARM64_REG_X0, 5)
    reached = {"hit": False}

    def hook(uc_, address, size, user):
        if address == stop:
            reached["hit"] = True
            uc_.emu_stop()

    uc.hook_add(UC_HOOK_CODE, hook)
    uc.emu_start(entry, STOP, count=10000)
    if not reached["hit"]:
        print("arm64-framecap: the run never reached 0x%x" % stop, file=sys.stderr)
        return 1
    sp = uc.reg_read(UC_ARM64_REG_SP)
    fp = uc.reg_read(UC_ARM64_REG_X29)
    lr = uc.reg_read(UC_ARM64_REG_LR)
    x0 = uc.reg_read(UC_ARM64_REG_X0)
    print("stack window 0x%x..0x%x" % (STACK_BASE, STACK_BASE + STACK_SIZE))
    print("captured pc 0x%x sp 0x%x fp 0x%x lr 0x%x x0 0x%x" % (stop, sp, fp, lr, x0))
    room = STACK_BASE + STACK_SIZE - sp
    data = uc.mem_read(sp, min(window, room))
    for off in range(0, window, 8):
        value = int.from_bytes(data[off:off + 8], "little")
        print("stack 0x%x %016x" % (sp + off, value))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
