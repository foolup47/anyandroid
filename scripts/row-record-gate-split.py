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
  3. every record-subject script in `scripts/` is in the record gate, so a new row cannot be written and left unrun;
  4. the record gate's marker names the tree, the commit, the record's digest and its heading count, and the digest is the
     one `docs/DECISIONS.md` has at the tip commit - not a working file that was never committed in that shape.
"""
import os
import re
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bash_interp import bash_interpreter  # noqa: E402

# A record row is a script whose subject is the record. The pattern is the naming convention plus the two entry-wide rows
# that predate it, and it is a list rather than a guess so a new row is either named here or matched by the pattern.
RECORD_SUBJECT = re.compile(r"^(row-entry-|entry-cold-gate|entry-tree-hash|entry-fence-coverage|row-record-)")

# The record-subject rows whose evidence is the code gate's log rather than the record: they are steps in scripts/gate.sh and
# are not record rows, because the log they read is the one the code gate writes. Each entry says which pass runs it and why,
# so the split stays a decision rather than a drift (docs/DECISIONS.md entry 930).
CODE_GATE_RECORD_SUBJECT = {
    "bash scripts/row-entry-figures.sh": "it compares the newest entry's figures block with the log the code gate writes, so the "
                                         "code gate is the only pass that can certify it",
}


def record_rows():
    out = subprocess.run([bash_interpreter("record gate split"), "scripts/record-gate.sh", "--list"], capture_output=True, text=True)
    if out.returncode != 0:
        # A row that shells out and prints nothing after the colon is a row that fails without saying why: on Windows the
        # script is run by Git Bash, so a failure there has a reason - a path, an unset variable under `set -u` - and the
        # reason is in one of the two streams (docs/DECISIONS.md entry 808).
        raise SystemExit(
            "record gate split: scripts/record-gate.sh --list exited %d; stdout %r; stderr %r"
            % (out.returncode, out.stdout.strip()[:400], out.stderr.strip()[:400])
        )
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
    code_named = set()
    for step in steps:
        for part in step.split():
            if part.startswith("scripts/"):
                code_named.add(os.path.basename(part))
    for path in sorted(os.listdir("scripts")):
        if not RECORD_SUBJECT.match(path) or not path.endswith((".py", ".sh")):
            continue
        if path in ("row-record-gate-split.py",):
            continue
        if path not in named:
            # A record-subject row that belongs to the other pass is allowed only by name, and only when the other pass really
            # runs it: an exception that excuses a row nothing runs is the silence this check exists to prevent.
            mine = [cmd for cmd in CODE_GATE_RECORD_SUBJECT if os.path.basename(cmd.split()[1]) == path]
            if mine:
                if path not in code_named:
                    problems.append("scripts/%s is declared as the code gate's record-subject row and scripts/gate.sh does not "
                                    "run it" % path)
                continue
            problems.append("scripts/%s is a record row and the record gate does not run it" % path)
    # The marker has to name the record the tip holds, not a working file: three cuts certified a record with more headings
    # than their commit carried, so the digest they quoted named a file no commit holds (docs/DECISIONS.md entry 807).
    marker = subprocess.run([bash_interpreter("record gate split"), "scripts/record-gate.sh", "--marker"], capture_output=True, text=True)
    if marker.returncode != 0:
        problems.append("scripts/record-gate.sh --marker failed: %s" % (marker.stderr.strip()[:160] or marker.stdout.strip()[:160]))
    else:
        fields = dict(
            (m.group(1), m.group(2))
            for m in re.finditer(r"(tree|commit|record|headings) (\S+)", marker.stdout)
        )
        committed = subprocess.run(["git", "show", "HEAD:docs/DECISIONS.md"], capture_output=True).stdout
        import hashlib

        want = hashlib.sha256(committed).hexdigest()[:8]
        if fields.get("record") != want:
            problems.append(
                "the record gate's marker names record %s and the tip's docs/DECISIONS.md hashes to %s"
                % (fields.get("record"), want)
            )
        counted = sum(1 for line in committed.decode("utf-8", "replace").splitlines() if re.match(r"^## [0-9]+\. ", line))
        if fields.get("headings") != str(counted):
            problems.append(
                "the record gate's marker names %s headings and the tip's record holds %d"
                % (fields.get("headings"), counted)
            )
        tip = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        if fields.get("commit") != tip:
            problems.append("the record gate's marker names commit %s and HEAD is %s" % (fields.get("commit"), tip))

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
