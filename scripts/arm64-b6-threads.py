#!/usr/bin/env python3
"""The oracle for rung B6's threaded fixture: run one guest body as several threads over one memory image.

Unicorn is QEMU's CPU core as a library, the same implementation `qemu-aarch64` drives. It emulates one
thread per instance, so the threads here run one after another over a memory image that is carried from one
to the next: thread 0 runs, its bytes are read back, thread 1 starts from those bytes, and so on. The
fixture's threads touch disjoint blocks, so the order they run in does not change the bytes either one leaves;
the entry for this slice says so and says what that does and does not establish about concurrent execution.

usage: arm64-b6-threads.py <blob> <base-hex> <symbols> <count>
prints what `crates/arm64/examples/threads.rs` prints: per thread the thread pointer and four registers, then
the shared region the threads wrote.
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM
from unicorn.arm64_const import (
    UC_ARM64_REG_PC,
    UC_ARM64_REG_LR,
    UC_ARM64_REG_X0,
    UC_ARM64_REG_X10,
    UC_ARM64_REG_TPIDR_EL0,
)

BLOCK = 0x20
FIRST_BLOCK = 0x1000
REGION = 0x1000
REGION_LEN = 0x100


def main(argv):
    # The count defaults to the two threads this fixture runs: the provenance assertion runs the oracle through
    # scripts/arm64-fixture.sh, which passes the blob, the base and the symbols and nothing else, and a rung whose count
    # were supplied only on the command line would have a golden nothing re-derived (docs/DECISIONS.md entry 606).
    if len(argv) < 4:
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
    count = int(argv[4]) if len(argv) > 4 else 2
    if "thread_body" not in where or "stop_point" not in where:
        print("arm64: the fixture has no thread_body or stop_point symbol", file=sys.stderr)
        return 1
    body = where["thread_body"]
    stop = where["stop_point"]

    size = REGION + REGION_LEN
    if base + len(blob) > size:
        size = base + len(blob)
    size = (size + 0xFFF) & ~0xFFF
    image = bytearray(size)
    image[base:base + len(blob)] = blob
    for i in range(count):
        at = FIRST_BLOCK + i * BLOCK + 0x10
        image[at:at + 8] = (0xA0 + i).to_bytes(8, "little")

    results = []
    for i in range(count):
        uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
        uc.mem_map(base, size)
        uc.mem_write(base, bytes(image))
        tpidr = FIRST_BLOCK + i * BLOCK
        uc.reg_write(UC_ARM64_REG_TPIDR_EL0, tpidr)
        uc.reg_write(UC_ARM64_REG_X10, 0x1000 + i)
        uc.reg_write(UC_ARM64_REG_LR, stop)
        uc.reg_write(UC_ARM64_REG_PC, body)
        uc.emu_start(body, stop, count=10000)
        regs = [uc.reg_read(UC_ARM64_REG_X0 + k) for k in range(4)]
        results.append((tpidr, regs))
        image = bytearray(uc.mem_read(base, size))

    print("threads %d" % count)
    for i, (tpidr, regs) in enumerate(results):
        labels = "".join(" x%d %016x" % (k, r) for k, r in enumerate(regs))
        print("thread %d tpidr %016x%s" % (i, tpidr, labels))
    words = []
    for k in range(REGION_LEN // 8):
        at = REGION + k * 8
        words.append("%016x" % int.from_bytes(image[at:at + 8], "little"))
    print("region %016x %s" % (REGION, " ".join(words)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
