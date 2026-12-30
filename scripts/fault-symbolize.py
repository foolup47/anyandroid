#!/usr/bin/env python3
"""Resolve the module offsets a fault record names into functions, from the build that produced the record.

It runs where the fault happened, on the artifacts that build left in `target/`, because a symbolizer on another host would
resolve a rebuilt binary's addresses and report a different build (docs/DECISIONS.md entry 881).

The overflow line names frames as `0x... [in anyandroid_shim.dll + 0x3e4e7]`. An offset is not a name: it tells a reader
that a frame is in the shim and nothing about which function called which. This takes a record and a module table
(`<module name>=<file>` pairs), and for every frame prints the function the offset falls in, or `unresolved` with the module
and offset it could not place - a dropped frame reads as a shorter stack, so nothing is dropped.
"""
import os
import re
import shutil
import subprocess
import sys

FRAME = re.compile(r"\[in ([^\]]+?) \+ 0x([0-9a-f]+)\]")


def symbols(path, nm):
    out = subprocess.run([nm, "-C", "--defined-only", path], capture_output=True, text=True)
    found = []
    for line in out.stdout.splitlines():
        parts = line.split()
        if len(parts) >= 3 and re.fullmatch(r"[0-9a-fA-F]+", parts[0]) and parts[1] in ("t", "T", "w", "W"):
            found.append((int(parts[0], 16), " ".join(parts[2:])))
    found.sort()
    return found


def nearest(table, offset):
    best = None
    for addr, name in table:
        if addr <= offset:
            best = (addr, name)
        else:
            break
    if best is None:
        return None
    return best[1], offset - best[0]


def main(argv):
    if len(argv) < 3:
        print("usage: symbolize.py RECORD MODULE=FILE...", file=sys.stderr)
        return 2
    record, pairs = argv[1], argv[2:]
    # A full path first: on this host the `llvm-nm-14` on PATH is a symlink that answers Permission denied when it is
    # executed through the shell's lookup, and a symbolizer that dies on its own tool name is the failure this row exists to
    # prevent (docs/DECISIONS.md entry 881).
    nm = None
    home = os.path.expanduser("~")
    candidates = [f"{home}/llvm/usr/bin/llvm-nm-14", f"{home}/llvm/usr/bin/llvm-nm"]
    candidates += [shutil.which("llvm-nm-14") or "", shutil.which("llvm-nm") or ""]
    for candidate in candidates:
        if not candidate or not os.path.exists(candidate):
            continue
        try:
            subprocess.run([candidate, "--version"], capture_output=True, check=False)
            nm = candidate
            break
        except (FileNotFoundError, PermissionError):
            continue
    tables = {}
    for pair in pairs:
        name, _, path = pair.partition("=")
        tables[name.lower()] = symbols(path, nm) if nm else []
    text = open(record, encoding="utf-8", errors="replace").read()
    resolved = unresolved = 0
    for line in text.splitlines():
        for module, offset in FRAME.findall(line):
            table = tables.get(module.lower().split("\\")[-1])
            hit = nearest(table, int(offset, 16)) if table else None
            if hit:
                name, delta = hit
                print(f"{module} + 0x{offset}: {name}" + (f" + 0x{delta:x}" if delta else ""))
                resolved += 1
            else:
                print(f"{module} + 0x{offset}: unresolved (no symbol in the module table at or below this offset)")
                unresolved += 1
    print(f"symbolize: {resolved} resolved, {unresolved} unresolved")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
