#!/usr/bin/env python3
"""The oracle for rung B6's two-module global-dynamic TLS fixture.

Unicorn emulates one thread per instance, so the tasks run one after another over an image carried from one to
the next. The resolver is serviced here the way the Rust harness services it: when the program counter reaches a
module's resolver address, this reads the descriptor the guest passed in x0, takes the module id from the
descriptor's second word, and answers with the offset from this thread's thread pointer to that module's block.
Each module has its own resolver address, so an answer cannot come from one shared piece of resolver code.

usage: arm64-b6c-tlsdesc.py <blob-a> <blob-b> <syms-a> <syms-b> <count>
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

MODULES = 2
TEXTS = [0x0000, 0x1000]
DESCS = [0x2000, 0x2020]
RESOLVERS = [0x3000, 0x3008]
FIRST_BLOCK = 0x4000
BLOCK_STRIDE = 0x100
MODULE_STRIDE = 0x40
BLOCK_LEN = 0x20
FIRST_STACK = 0x6000
STACK_LEN = 0x100
IMAGE = 0x8000


def read_syms(path):
    out = {}
    for line in open(path, encoding="utf-8"):
        parts = line.split()
        if len(parts) >= 3:
            out[parts[2]] = int(parts[0], 16)
        elif len(parts) == 2:
            out[parts[0]] = int(parts[1], 16)
    return out


def main(argv):
    if len(argv) < 6:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    count = int(argv[5])
    image = bytearray(IMAGE)
    entries = []
    for m in range(MODULES):
        blob = open(argv[1 + m * 2], "rb").read()
        syms = read_syms(argv[2 + m * 2])
        probe, stop = ("probe_a", "stop_a") if m == 0 else ("probe_b", "stop_b")
        base = TEXTS[m]
        image[base:base + len(blob)] = blob
        desc = DESCS[m]
        image[desc:desc + 8] = RESOLVERS[m].to_bytes(8, "little")
        image[desc + 8:desc + 16] = (m + 1).to_bytes(8, "little")
        entries.append((syms[probe], syms[stop], base))

    tasks = []
    for t in range(count):
        for m in range(MODULES):
            entry, stop, base = entries[m]
            tasks.append({"t": t, "m": m, "pc": base + entry, "stop": base + stop})

    served = 0
    results = []
    for task in tasks:
        uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
        uc.mem_map(0, IMAGE)
        uc.mem_write(0, bytes(image))
        t, m = task["t"], task["m"]
        tpidr = FIRST_BLOCK + t * BLOCK_STRIDE + m * MODULE_STRIDE
        uc.reg_write(UC_ARM64_REG_TPIDR_EL0, tpidr)
        uc.reg_write(UC_ARM64_REG_SP, FIRST_STACK + (t * MODULES + m) * STACK_LEN + STACK_LEN // 2)
        uc.reg_write(UC_ARM64_REG_X0, 10 * t + m + 1)
        uc.reg_write(UC_ARM64_REG_LR, task["stop"])
        pc = task["pc"]
        uc.reg_write(UC_ARM64_REG_PC, pc)
        steps = 0
        while pc != task["stop"]:
            steps += 1
            if steps > 1000:
                print("arm64: a task did not stop", file=sys.stderr)
                return 1
            if pc in RESOLVERS:
                which = RESOLVERS.index(pc)
                desc = uc.reg_read(UC_ARM64_REG_X0)
                module = int.from_bytes(uc.mem_read(desc + 8, 8), "little")
                if module != which + 1:
                    print("arm64: resolver %d was asked for module %d" % (which, module), file=sys.stderr)
                    return 1
                block = FIRST_BLOCK + t * BLOCK_STRIDE + which * MODULE_STRIDE
                uc.reg_write(UC_ARM64_REG_X0, (block - tpidr) & 0xFFFFFFFFFFFFFFFF)
                served += 1
                # The `blr` left its own return address in the link register; the resolver returns there.
                pc = uc.reg_read(UC_ARM64_REG_LR)
                uc.reg_write(UC_ARM64_REG_PC, pc)
                continue
            uc.emu_start(pc, 0, count=1)
            pc = uc.reg_read(UC_ARM64_REG_PC)
        results.append((t, m, tpidr, uc.reg_read(UC_ARM64_REG_X0)))
        image = bytearray(uc.mem_read(0, IMAGE))

    print("threads %d modules %d resolvers %d" % (count, MODULES, served))
    for t, m, tpidr, ret in results:
        print("task %d %d tpidr %016x ret %016x" % (t, m + 1, tpidr, ret))
    for t in range(count):
        for m in range(MODULES):
            at = FIRST_BLOCK + t * BLOCK_STRIDE + m * MODULE_STRIDE
            words = []
            for k in range(BLOCK_LEN // 8):
                words.append("%016x" % int.from_bytes(image[at + k * 8:at + k * 8 + 8], "little"))
            print("block %d %d %s" % (t, m + 1, " ".join(words)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
