#!/usr/bin/env python3
"""The executable tree an entry names is recomputed here, not copied by hand.

The defect this exists for: entry 424 stated the executable-tree hash of the bundle before it, because a number had been
copied from a terminal into a sentence and the tree changed afterwards. A guarantee written down but not checked is a
guarantee that is already false (docs/DECISIONS.md entry 425).

What it checks: the newest entry states a hash and a file count for the executable tree - every tracked file, read from
`git ls-files` - and this recomputes both over the tree it is run in. It used to be a hand-written `find` over four
directories and five extensions, which certified 426 of the tree's 797 files and missed `.cpp`, `.s`, `.h`, `.java` and
everything outside those four directories: a bundle that changed only assembly or a Java fixture moved nothing, and the
number still read like the whole tree (docs/DECISIONS.md entry 457). The recipe it prints is the one it runs, exclusions
included, since entry 616; entries 458 to 615 quote the older line, which named the command and not what it leaves out. The hash is the sha256 of the sorted `sha256sum` lines, first 16 hex characters, which is the shape the entries
quote. A tree that differs from the entry's number is red, and the line names both values so a reader sees which changed.

A file that is not staged is not in `git ls-files` and so is not in the hash: a new file is invisible until `git add`. That
is the behaviour to want - the number refuses to certify a tree it cannot see - and it is why a bundle's new files are
added before the entry that states the hash is written (docs/DECISIONS.md entry 460).
"""
import hashlib
import os
import re
import subprocess
import sys

FIRST_CHECKED = 424
DOC = "docs/DECISIONS.md"
# Files git tracks and this check does not hash, each named here with why. One file is excluded: the record itself, because
# it holds the entry that states the hash (docs/DECISIONS.md entry 458). Everything else in `git ls-files` is hashed.
EXCLUDED = {
    # The file that carries the entry states the hash of the tree it was cut from, so it cannot be part of what that hash
    # certifies: writing the entry would change the number the entry states, and no value could ever be right.
    "docs/DECISIONS.md": "holds the entry that states the hash",
}
HEADING = re.compile(r"^## (\d+)\. ", re.M)
STATED = re.compile(r"^Executable tree: `([0-9a-f]{16})` over (\d+) files", re.M)


def executable_files():
    """Every tracked file, which is exactly the set a bundle carries."""
    listed = subprocess.run(
        ["git", "ls-files", "-z"], capture_output=True, check=True
    ).stdout.split(b"\0")
    found = []
    for raw in listed:
        if not raw:
            continue
        path = raw.decode()
        if path in EXCLUDED:
            continue
        if not os.path.exists(path):
            # Tracked but deleted in the worktree: the bundle would not carry it, and silently hashing nothing would be a
            # smaller set than the tree. Named rather than skipped.
            raise SystemExit("entry tree hash: %s is tracked and missing from this tree" % path)
        found.append(path)
    return sorted(found)


def tree_hash(paths):
    lines = []
    for path in paths:
        with open(path, "rb") as handle:
            digest = hashlib.sha256(handle.read()).hexdigest()
        lines.append("%s  %s" % (digest, path))
    return hashlib.sha256(("\n".join(lines) + "\n").encode()).hexdigest()[:16]


# The recipe printed beside the number has to be the whole recipe: a reader who follows the printed line and gets a
# different value has been told a false thing by a check that is right. It was missing both of its own exclusions - the file
# that carries the entry, and the truncation to 16 hex characters - so the printed command alone gives a different number
# over a different file count (docs/DECISIONS.md entry 616).
# The command is the one that produces the number, not a description of it: it drops the file that carries the entry and
# takes the first 16 hex characters, so a reader who follows the printed line gets the stated value rather than a different
# digest over a different set (docs/DECISIONS.md entry 632).
RECIPE = (
    'Executable tree: `TREEHASH` over TREEFILES files, by `python3 scripts/entry-tree-recipe.py HEAD`, which hashes each committed blob that `git ls-tree -r HEAD` names and leaves out docs/DECISIONS.md (the file that carries the entry cannot certify the hash it states). It reads the commit rather than the checkout, so a Windows checkout whose line endings differ computes the same value (docs/DECISIONS.md entry 646); recomputed by `scripts/entry-tree-hash.py`.'
)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DOC
    text = open(path, encoding="utf-8").read()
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
    recipe = subprocess.run(
        ["python3", "scripts/entry-tree-recipe.py", "HEAD"], capture_output=True, text=True, encoding="utf-8"
    )
    if recipe.returncode != 0:
        print("entry tree hash: FAILED: the tree recipe did not run: %s" % recipe.stderr.strip())
        return 1
    computed, computed_count = recipe.stdout.split()
    actual = computed
    # The recipe, printed with the number, so a reader can arrive at the same value without reading this file.
    print("entry tree hash: reproduced by: %s" % RECIPE)
    if not stated:
        print(
            "entry tree hash: entry %d states no executable-tree hash, so the tree it was cut from cannot be checked"
            % number
        )
        return 1
    if stated.group(1) != actual or str(stated.group(2)) != computed_count:
        print(
            "entry tree hash: entry %d states `%s` over %s files and this tree computes `%s` over %s files"
            % (number, stated.group(1), stated.group(2), actual, computed_count)
        )
        return 1
    print(
        "entry tree hash: entry %d states `%s` over %s files, and this tree computes the same value by the recipe above"
        % (number, actual, computed_count)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
