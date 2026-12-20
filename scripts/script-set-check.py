#!/usr/bin/env python3
"""Every script the gate names must exist in the tree.

The gate invokes a fixed list of scripts under scripts/. When one of those is missing from the tree, the gate
either fails for a reason unrelated to the code under test or, worse, quietly runs without it. This check reads
the names out of scripts/gate.sh and fails when one of them is not present, so the two sets cannot drift apart
unnoticed (docs/DECISIONS.md entry 258).

Usage: script-set-check.py [gate.sh] [scripts dir]
"""
import os
import re
import sys

CALLED = re.compile(r"scripts/[A-Za-z0-9_.-]+\.(?:sh|py)")


def main(argv):
    gate = argv[1] if len(argv) > 1 else "scripts/gate.sh"
    root = argv[2] if len(argv) > 2 else "scripts"
    text = open(gate, encoding="utf-8").read()
    called = sorted(set(CALLED.findall(text)))
    present = set()
    for name in os.listdir(root):
        if name.endswith(".sh") or name.endswith(".py"):
            present.add("scripts/" + name)
    missing = [c for c in called if c not in present]
    uncalled = sorted(present - set(called))
    print(
        "script set: %d named by the gate, %d present, %d present but never named"
        % (len(called), len(present), len(uncalled))
    )
    if missing:
        for name in missing:
            print("script set: the gate names a script that is not here: %s" % name)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
