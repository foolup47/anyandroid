#!/usr/bin/env python3
"""A command substitution whose failure is handled must say so on its own line.

The hazard this checks for: under `set -e`, `out=$(command)` exits the shell when the command fails, before the next line can
read `$?`. The form that works is `rc=0; out=$(command) || rc=$?`. Four instances of the bug have been found by hand - entry 504's
`out=$(...)`, 506's `guest_line`, 507's `shim_line` and 512's `dll_out` - each in a row that was supposed to report a failure and
instead died silently or reported the wrong thing. This looks for the shape rather than for the instance: an assignment from a
command substitution, with `$?` read within the next three lines, and no `||` on the assignment line.

What it does not see: a status read through another variable, a substitution whose failure is genuinely fatal (which is the
default and needs no handler), and a `$?` read much later than three lines. Those are the reasons it is a rule with a check rather
than a proof.
"""
import os
import re
import sys

ASSIGN = re.compile(r"^\s*([A-Za-z_][A-Za-z0-9_]*)=\$\([^(]")
STATUS = re.compile(r"\$\?|\b([A-Za-z_][A-Za-z0-9_]*)_rc\b")


def scripts(root):
    for base, _dirs, files in os.walk(os.path.join(root, "scripts")):
        for name in sorted(files):
            if name.endswith(".sh"):
                yield os.path.join(base, name)


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    found = []
    for path in scripts(root):
        try:
            lines = open(path, errors="replace", encoding="utf-8").read().splitlines()
        except OSError:
            continue
        for i, line in enumerate(lines):
            m = ASSIGN.match(line)
            if not m or "||" in line:
                continue
            name = m.group(1)
            for j in range(i + 1, min(i + 4, len(lines))):
                if STATUS.search(lines[j]) and (name in lines[j] or "$?" in lines[j]):
                    found.append((os.path.relpath(path, root), i + 1, line.strip(), lines[j].strip()))
                    break
    for path, line_no, line, read in found:
        print("%s:%d: %s - and line %d reads its status, with no `|| rc=$?` on the assignment" % (path, line_no, line, line_no + 1))
    print("shell status capture: %d assignment(s) read their status after a bare command substitution" % len(found))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
