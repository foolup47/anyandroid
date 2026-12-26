#!/usr/bin/env python3
"""The record rows are in the record gate and nowhere else, and the record gate runs every one of them.

The defect this exists for (docs/DECISIONS.md entry 806): the executable tree is hashed with `docs/DECISIONS.md` left out,
because the record carries the entry that states the hash, and the entry is written last - so a chunked pass cannot certify
the entry it is part of, and every cut before this one shipped a log whose record rows had read a record that did not yet
contain that entry. The fix is two gates: `scripts/gate.sh` for the executable tree, `scripts/record-gate.sh` for the record.
A split that is not checked drifts back the moment someone adds a record row to the wrong file, so this row checks the split
itself.

What it asserts:
  1. no command in the record gate is also a step in the code gate;
  2. every script the record gate names exists;
  3. every record-subject script in `scripts/` is in the record gate, so a new row cannot be written and left unrun.
"""
import os
import re
import subprocess
import sys

# A record row is a script whose subject is the record. The pattern is the naming convention plus the two entry-wide rows
# that predate it, and it is a list rather than a guess so a new row is either named here or matched by the pattern.
RECORD_SUBJECT = re.compile(r"^(row-entry-|entry-cold-gate|entry-tree-hash|entry-fence-coverage|row-record-)")


def record_rows():
    out = subprocess.run(["bash", "scripts/record-gate.sh", "--list"], capture_output=True, text=True)
    if out.returncode != 0:
        raise SystemExit("record gate split: scripts/record-gate.sh --list failed: %s" % (out.stderr.strip()[:200]))
    return [line.strip() for line in out.stdout.splitlines() if line.strip()]


def code_steps():
    steps = []
    for line in open("scripts/gate.sh", encoding="utf-8"):
        m = re.match(r"^step(?:_linux)?\s+(?:.*?\s)?(\S+.*)$", line.rstrip("\n"))
        if line.startswith("step ") or line.startswith("step_linux "):
            steps.append(line.strip())
    return steps


def main():
    rows = record_rows()
    steps = code_steps()
    problems = []
    for row in rows:
        for step in steps:
            if row in step:
                problems.append("the record row `%s` is also a step in scripts/gate.sh: %s" % (row, step[:80]))
        script = row.split()[1] if row.split()[0] in ("bash", "python3") else row.split()[0]
        if not os.path.exists(script):
            problems.append("the record gate names %s, which is not in this tree" % script)
    named = set()
    for row in rows:
        parts = row.split()
        for part in parts:
            if part.startswith("scripts/"):
                named.add(os.path.basename(part))
    for path in sorted(os.listdir("scripts")):
        if not RECORD_SUBJECT.match(path) or not path.endswith((".py", ".sh")):
            continue
        if path in ("row-record-gate-split.py",):
            continue
        if path not in named:
            problems.append("scripts/%s is a record row and the record gate does not run it" % path)
    if problems:
        for problem in problems:
            print("record gate split: FAILED: %s" % problem)
        print("record gate split: %d problem(s) across %d record row(s) and %d code step(s)" % (len(problems), len(rows), len(steps)))
        return 1
    print(
        "record gate split: %d record row(s) run in scripts/record-gate.sh and none of them is a step in scripts/gate.sh, which carries %d step(s) of its own"
        % (len(rows), len(steps))
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
