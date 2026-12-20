#!/usr/bin/env python3
"""The oracle for rung B6's compiled `__thread` fixture.

Unicorn emulates one thread per instance, so the threads here run one after another over a memory image that is
carried from one to the next. The fixture's threads write only their own TLS blocks, which start at different
addresses because each instance is given a different TPIDR_EL0, so the order they run in does not change the
bytes either one leaves. That is what this compares: the registers each thread returned and the bytes of its
own block.

usage: arm64-b6b-tls.py <blob> <base-hex> <symbols> <count>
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

BLOCK = 0x40
BLOCK_LEN = 0x30
FIRST_BLOCK = 0x1000
FIRST_STACK = 0x1800
STACK_LEN = 0x100
IMAGE = 0x2000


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
    count = int(argv[4])
    if "tls_probe" not in where or "tls_stop" not in where:
        print("arm64: the fixture has no tls_probe or tls_stop symbol", file=sys.stderr)
        return 1
    entry = where["tls_probe"]
    stop = where["tls_stop"]

    size = max(IMAGE, base + len(blob))
    size = (size + 0xFFF) & ~0xFFF
    image = bytearray(size)
    image[base:base + len(blob)] = blob

    results = []
    for i in range(count):
        uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
        uc.mem_map(base, size)
        uc.mem_write(base, bytes(image))
        tpidr = FIRST_BLOCK + i * BLOCK
        sp = FIRST_STACK + i * STACK_LEN + STACK_LEN // 2
        uc.reg_write(UC_ARM64_REG_TPIDR_EL0, tpidr)
        uc.reg_write(UC_ARM64_REG_SP, sp)
        uc.reg_write(UC_ARM64_REG_X0, 5 + 5 * i)
        uc.reg_write(UC_ARM64_REG_LR, stop)
        uc.reg_write(UC_ARM64_REG_PC, entry)
        uc.emu_start(entry, stop, count=10000)
        results.append((tpidr, sp, uc.reg_read(UC_ARM64_REG_X0)))
        image = bytearray(uc.mem_read(base, size))

    print("threads %d entry tls_probe" % count)
    for i, (tpidr, sp, ret) in enumerate(results):
        print("thread %d tpidr %016x sp %016x ret %016x" % (i, tpidr, sp, ret))
    for i in range(count):
        at = FIRST_BLOCK + i * BLOCK
        words = []
        for k in range(BLOCK_LEN // 8):
            words.append("%016x" % int.from_bytes(image[at + k * 8:at + k * 8 + 8], "little"))
        print("block %d %s" % (i, " ".join(words)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
