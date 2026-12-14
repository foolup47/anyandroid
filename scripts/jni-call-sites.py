#!/usr/bin/env python3
"""Enumerate the pinned object's calls through a JNI table entry, and classify where the argument comes from.

Every number entry 384 quotes comes from this script, so the numbers are reproducible rather than a one-off run of
objdump. It takes an already-produced disassembly (`objdump -d --no-show-raw-insn`) on stdin or as a path, finds every
`call *OFFSET(%reg)` - the shape of a call through a function table - and for each one looks back for the last
instruction that writes `%rsi` (the second argument, which is the name argument for FindClass and GetEnv alike).

The classification rule, in the words this script implements:

* a `lea` whose base is `%rsp` or `%rbp` is a **stack slot**;
* a `lea` with a rip-relative displacement and a `#` comment naming a target is **rodata**, and the target is printed;
* any other write to `%rsi` - a `mov` from a register, a `mov` from a stack slot, an arithmetic instruction - is
  **register**, because the value came through a register even when the register was loaded from the stack;
* a site with no write to `%rsi` in the window is **no-write-in-window**.

The window is eight instructions before the call, which is a heuristic: a site that loads `%rsi` earlier than that is
counted as no-write-in-window rather than guessed at.
"""
import re
import sys

WINDOW = 8
CALL = re.compile(r"call\s+\*0x([0-9a-f]+)\(%r\w+\)")
WRITE_RSI = re.compile(r",\s*%rsi\s*(#.*)?$")


def classify(instruction):
    if re.search(r"lea\s+[^,]*(%rsp|%rbp)", instruction):
        return "stack-slot", None
    m = re.search(r"lea\s+[^,]+,%rsi\s+#\s+([0-9a-f]+)", instruction)
    if m:
        return "rodata", int(m.group(1), 16)
    return "register", None


def main():
    args = [a for a in sys.argv[1:]]
    offset_of_interest = 0x30
    if "--offset" in args:
        at = args.index("--offset")
        offset_of_interest = int(args[at + 1], 0)
        del args[at:at + 2]
    text = open(args[0]).read() if args else sys.stdin.read()
    lines = text.splitlines()
    totals = {"stack-slot": 0, "rodata": 0, "register": 0, "no-write-in-window": 0}
    per_offset = {}
    rodata = []
    for index, line in enumerate(lines):
        m = CALL.search(line)
        if not m:
            continue
        offset = int(m.group(1), 16)
        per_offset[offset] = per_offset.get(offset, 0) + 1
        if offset != offset_of_interest:
            continue
        window = lines[max(0, index - WINDOW):index]
        write = None
        for earlier in reversed(window):
            if WRITE_RSI.search(earlier):
                write = earlier
                break
        if write is None:
            totals["no-write-in-window"] += 1
            continue
        kind, target = classify(write)
        totals[kind] += 1
        if kind == "rodata":
            rodata.append((line.split(":")[0].strip(), target))
    print(
        "jni-call-sites: %d calls through a table, %d of them through offset 0x%x, window %d instructions"
        % (sum(per_offset.values()), per_offset.get(offset_of_interest, 0), offset_of_interest, WINDOW)
    )
    for kind in ("rodata", "stack-slot", "register", "no-write-in-window"):
        print("jni-call-sites: %s: %d" % (kind, totals[kind]))
    for site, target in rodata:
        print("jni-call-sites: rodata site %s passes 0x%x" % (site, target))
    return 0


if __name__ == "__main__":
    sys.exit(main())
