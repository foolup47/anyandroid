#!/usr/bin/env python3
"""The routed names from a hostresolve log, and nothing else (docs/DECISIONS.md entry 332).

    python3 scripts/routed-block.py < hostresolve-log > names

The index prints a block between `host-resolve: routed-begin` and `host-resolve: routed-end`, one name per line. This
reads that block and refuses anything inside it that is not a C identifier - because the first version of this row
parsed the prose instead, and read the index's own summary line as a name:
`the platform provides 823 census name(s), and the baseline does not list it` (entry 332). A parser that silently eats a
line it does not recognise is the same defect as the ones that keep costing runs here.

A block that is missing, empty or unclosed is an error: the count it would produce is a number about nothing.
"""

import re
import sys

NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
BEGIN = "host-resolve: routed-begin"
END = "host-resolve: routed-end"


def main() -> int:
    inside = False
    closed = False
    names = []
    bad = []
    for number, line in enumerate(sys.stdin, start=1):
        line = line.rstrip("\n")
        if line == BEGIN:
            inside, closed = True, False
            continue
        if line == END:
            inside, closed = False, True
            continue
        if not inside:
            continue
        if not NAME.match(line):
            bad.append((number, line))
            continue
        names.append(line)
    if not closed:
        print("routed-block: the log carries no %s, so there is no block to read" % END)
        return 1
    if bad:
        for number, line in bad:
            print("routed-block: line %d of the log is inside the block and is not a name: %s" % (number, line))
        print("routed-block: %d line(s) inside the block did not look like a name" % len(bad))
        return 1
    if not names:
        print("routed-block: the block is empty, which is the state entry 321 found and not a measurement")
        return 1
    for name in sorted(names):
        print(name)
    print("routed-block: %d name(s) read from the block" % len(names), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
