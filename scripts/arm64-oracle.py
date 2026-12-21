#!/usr/bin/env python3
"""The oracle for the AArch64 rungs: run each fixture case through Unicorn and print what it left.

Unicorn is QEMU's CPU core as a library, which is the same instruction implementation `qemu-aarch64`
drives. It is used here rather than the `qemu-aarch64` binary because that binary refuses a
hand-written ELF in this environment and runs a linked one, while Unicorn takes the blob the
interpreter takes, at the same addresses, so both sides execute identical bytes with no second
build and no linker on the host.

usage: arm64-oracle.py [--cpu=max] <blob> <base-hex> <symbols>
prints one line per case: `name <x0> ... <x7> nzcv=<hex>`

`--cpu=max` runs the widest CPU model the library has instead of its default. The default model predates the
LSE atomics (LDADD, SWP, CAS) and raises an undefined-instruction exception on them, so the fixture that runs
those instructions asks for it; a fixture that does not asks for nothing and gets the same model it always got.
"""
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_CODE
from unicorn.arm64_const import (
    UC_ARM64_REG_PC,
    UC_ARM64_REG_SP,
    UC_ARM64_REG_LR,
    UC_ARM64_REG_NZCV,
    UC_ARM64_REG_FPCR,
    UC_ARM64_REG_FPSR,
    UC_ARM64_REG_X0,
)

STOP = 0xDEADBEEFDEADBEEF
# The stack pointer both runners start a case at. It is above every mapping either of them makes, so a case that only
# adjusts and reads it never touches unmapped memory, and a case that stores through it would fault in both.
STACK_POINTER = 0x100000000


def main(argv):
    cpu = None
    args = []
    for a in argv[1:]:
        if a == "--cpu=max":
            cpu = "max"
        elif a.startswith("--"):
            print("arm64: unknown option %s" % a, file=sys.stderr)
            return 2
        else:
            args.append(a)
    if len(args) < 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    blob = open(args[0], "rb").read()
    base = int(args[1], 16)
    symbols = []
    for line in open(args[2], encoding="utf-8"):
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
    if cpu == "max":
        from unicorn.arm64_const import UC_CPU_ARM64_MAX

        uc.ctl_set_cpu_model(UC_CPU_ARM64_MAX)
    uc.mem_map(base, size)
    uc.mem_write(base, blob)

    for name, addr in symbols:
        if not name.startswith("case_"):
            continue
        # The memory is put back before every case. One Uc instance runs the whole file, so a case that writes into the
        # arena used to change what a later case read, and the per-case results then depended on the order the cases ran
        # in: `case_41` read two `bl` words in the forward order and the input value in the reverse one. The interpreter
        # builds a fresh machine per case, so this is the oracle catching up rather than a fixture that touches its
        # neighbours (docs/DECISIONS.md entry 672).
        uc.mem_write(base, blob)
        uc.reg_write(UC_ARM64_REG_PC, addr)
        for i, v in enumerate(inputs):
            uc.reg_write(UC_ARM64_REG_X0 + i, v)
        uc.reg_write(UC_ARM64_REG_LR, STOP)
        # The stack pointer is set to the same constant the interpreter's runner uses, because a case that reads SP
        # compares a value the two runners otherwise disagree about: Unicorn starts it at 0x2d88 and the interpreter at 0,
        # and no existing case read it, so the difference had never shown (docs/DECISIONS.md entry 626).
        uc.reg_write(UC_ARM64_REG_SP, STACK_POINTER)
        # Every case starts from flags zero on both sides, so a case that does not touch the flags reports the
        # zero it started from rather than the flags the case before it left behind.
        uc.reg_write(UC_ARM64_REG_NZCV, 0)
        # The same for the floating point control and status registers: a case that sets a rounding mode
        # must not hand it to the next one, and the interpreter builds a fresh machine per case.
        uc.reg_write(UC_ARM64_REG_FPCR, 0)
        uc.reg_write(UC_ARM64_REG_FPSR, 0)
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
