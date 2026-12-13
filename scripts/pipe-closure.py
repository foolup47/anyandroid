#!/usr/bin/env python3
"""Which shell scripts in this tree can die of a closed pipe.

    scripts/pipe-closure.py [--strict]

`echo "$x" | grep -q pat` is a pipeline whose reader exits as soon as it matches, which closes the pipe under the
writer. With `set -euo pipefail` - which every row in this tree sets - the writer's SIGPIPE becomes the pipeline's exit
status and the row dies of a reason that is not its own assertion. It is also timing dependent: the write completes if
the output fits the pipe buffer before the reader exits, so the same row passes alone and fails in the gate
(docs/DECISIONS.md entry 345).

The fix is a here-string, `grep -q pat <<< "$x"`, which has no writer process to signal. This reports every remaining
`| grep -q` and `| grep -qx*` in scripts/, so the next one is caught before it goes red on a runner.
"""

import re
import sys
from pathlib import Path

PATTERN = re.compile(r"\|\s*grep\s+-[a-zA-Z]*q")
EXCEPTIONS = Path("scripts/pipe-closure-exceptions.txt")


def main():
    strict = "--strict" in sys.argv[1:]
    declared = set()
    if EXCEPTIONS.exists():
        for line in EXCEPTIONS.read_text(encoding="utf-8").splitlines():
            stripped = line.strip()
            if stripped and not stripped.startswith("#"):
                declared.add(stripped.split()[0])

    defects = []
    for path in sorted(Path("scripts").glob("*.sh")):
        for number, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
            if line.lstrip().startswith("#"):
                continue
            if not PATTERN.search(line):
                continue
            if f"{path}:{number}" in declared:
                continue
            defects.append((path, number, line.strip()))

    for path, number, line in defects:
        print(f"{path}:{number}: a pipeline whose reader can exit early, so the writer can die of SIGPIPE: {line[:120]}")
    if defects:
        print(f"pipe closure: {len(defects)} pipeline(s) that can die of a closed pipe")
    else:
        print(f"pipe closure: no shell script in scripts/ pipes into grep -q, which is the shape that dies of SIGPIPE ({len(declared)} exception(s))")
    return 1 if strict and defects else 0


if __name__ == "__main__":
    sys.exit(main())
