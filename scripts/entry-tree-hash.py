#!/usr/bin/env python3
"""The executable tree an entry names is recomputed here, not copied by hand.

The defect this exists for: entry 424 stated the executable-tree hash of the bundle before it, because a number had been
copied from a terminal into a sentence and the tree changed afterwards. A guarantee written down but not checked is a
guarantee that is already false (docs/DECISIONS.md entry 425).

What it checks: the newest entry states a hash and a file count for the executable tree - every `.sh`, `.py`, `.yml`,
`.rs` and `.c` file under `scripts/`, `fixtures/`, `.github/` and `crates/` - and this recomputes both over the tree it is
run in. The hash is the sha256 of the sorted `sha256sum` lines, first 16 hex characters, which is the shape the entries
quote. A tree that differs from the entry's number is red, and the line names both values so a reader sees which changed.
"""
import hashlib
import os
import re
import subprocess
import sys

FIRST_CHECKED = 424
DOC = "docs/DECISIONS.md"
ROOTS = ["scripts", "fixtures", ".github", "crates"]
SUFFIXES = (".sh", ".py", ".yml", ".rs", ".c")
HEADING = re.compile(r"^## (\d+)\. ", re.M)
STATED = re.compile(r"^Executable tree: `([0-9a-f]{16})` over (\d+) files", re.M)


def executable_files():
    found = []
    for root in ROOTS:
        for directory, _dirs, names in os.walk(root):
            for name in names:
                if name.endswith(SUFFIXES):
                    found.append(os.path.join(directory, name).replace(os.sep, "/"))
    return sorted(found)


def tree_hash(paths):
    lines = []
    for path in paths:
        with open(path, "rb") as handle:
            digest = hashlib.sha256(handle.read()).hexdigest()
        lines.append("%s  %s" % (digest, path))
    return hashlib.sha256(("\n".join(lines) + "\n").encode()).hexdigest()[:16]


RECIPE = (
    "find scripts fixtures .github crates -type f \\( -name '*.sh' -o -name '*.py' -o -name '*.yml' -o -name '*.rs'"
    " -o -name '*.c' \\) | LC_ALL=C sort | xargs sha256sum | sha256sum"
)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DOC
    text = open(path).read()
    heads = list(HEADING.finditer(text))
    if not heads:
        print("entry tree hash: %s defines no entry, so there is nothing to check" % path)
        return 1
    newest = heads[-1]
    number = int(newest.group(1))
    if number < FIRST_CHECKED:
        print("entry tree hash: the newest entry is %d, before the rule starts at %d, so nothing is checked" % (number, FIRST_CHECKED))
        return 0
    body = text[newest.start() :]
    stated = STATED.search(body)
    paths = executable_files()
    actual = tree_hash(paths)
    # The recipe, printed with the number, so a reader can arrive at the same value without reading this file.
    print("entry tree hash: reproduced by: %s" % RECIPE)
    if not stated:
        print(
            "entry tree hash: entry %d states no executable-tree hash, so the tree it was cut from cannot be checked"
            % number
        )
        return 1
    if stated.group(1) != actual or int(stated.group(2)) != len(paths):
        print(
            "entry tree hash: entry %d states `%s` over %s files and this tree computes `%s` over %d files"
            % (number, stated.group(1), stated.group(2), actual, len(paths))
        )
        return 1
    print(
        "entry tree hash: entry %d states `%s` over %d files, and this tree computes the same value by the recipe above"
        % (number, actual, len(paths))
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
