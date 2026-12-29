#!/usr/bin/env python3
"""The base an entry's diff section names must be the commit's own parent.

Why this exists: `scripts/row-entry-numstat.py` recomputes the diff against whatever base the entry names, so an entry that
names the wrong base is checked against the wrong base and passes - a reader agreeing with a producer about the wrong thing.
It happened three times in one night, the last time with the previous cut's refused head, which is a commit that never
shipped (docs/DECISIONS.md entry 850).

usage: entry-diff-base.py [--file PATH] [--parent SHA]
Prints the base the newest entry states, the commit's parent, and refuses when they differ. A record with no diff section, or
a section that names no base, is a failure rather than a silence.
"""
import re
import subprocess
import sys

DIFF = re.compile(r"^\*\*\d+[a-z]?\. The diff, as files and line counts\.\*\*(.*)$", re.M)
BASE = re.compile(r"against ([0-9a-f]{7,40})")


def newest_entry(text):
    starts = [m.start() for m in re.finditer(r"^## \d+\.", text, re.M)]
    return text[starts[-1]:] if starts else ""


def stated_base(text):
    match = DIFF.search(newest_entry(text))
    if not match:
        return None, "the newest entry has no diff section, so no base is stated"
    found = BASE.search(match.group(1))
    if not found:
        return None, "the newest entry's diff section names no base"
    return found.group(1), None


def parent_of_head():
    out = subprocess.run(["git", "rev-parse", "HEAD^"], capture_output=True, text=True)
    if out.returncode != 0:
        return None, out.stderr.strip()
    return out.stdout.strip(), None


def main(argv):
    path = "docs/DECISIONS.md"
    parent = None
    index = 1
    while index < len(argv):
        if argv[index] == "--file":
            path = argv[index + 1]
            index += 2
        elif argv[index] == "--parent":
            parent = argv[index + 1]
            index += 2
        else:
            print("entry diff base: unexpected argument %s" % argv[index], file=sys.stderr)
            return 2
    with open(path, encoding="utf-8") as handle:
        text = handle.read()
    stated, why = stated_base(text)
    if stated is None:
        print("entry diff base: FAILED: %s" % why)
        return 1
    if parent is None:
        parent, why = parent_of_head()
        if parent is None:
            print("entry diff base: FAILED: the commit's parent could not be read: %s" % why)
            return 1
    print("entry diff base: the newest entry states %s" % stated)
    print("entry diff base: the commit's parent is %s" % parent)
    if not parent.startswith(stated):
        print(
            "entry diff base: FAILED: the entry's diff is taken against %s and this commit's parent is %s, so every count in that section was computed against a commit that is not the one this cut sits on"
            % (stated, parent)
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
