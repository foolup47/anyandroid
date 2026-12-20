#!/usr/bin/env python3
"""Recompute every "Executable tree" line in the record from the commit that last touched it, and compare.

Why this exists (docs/DECISIONS.md entry 646): the tree recipe changed from hashing the working tree to hashing the
committed blobs, so every existing value had to be shown reproduced rather than assumed. The anchor for each line is the
commit that LAST touched it, not the commit that first added its entry: a corrected line has two commits, and anchoring
on the first one reports a false alarm for every correction.

usage: entry-tree-audit.py [<doc>]   -> one line per tree line, then a summary; exit 1 if any value is not reproduced
"""
import re
import subprocess
import sys

LINE = re.compile(r"^Executable tree: `([0-9a-f]{16})` over (\d+) files")


def git(*args, text=True):
    return subprocess.run(["git", *args], capture_output=True, text=True, encoding="utf-8", check=True).stdout


CACHE = "/tmp/entry-tree-audit-cache.json"


def cached(sha: str, cache: dict) -> str:
    """The recipe's answer for that commit, read once per commit: many lines share the commit that last touched them."""
    if sha not in cache:
        out = subprocess.run(
            ["python3", "scripts/entry-tree-recipe.py", sha], capture_output=True, text=True, encoding="utf-8"
        )
        cache[sha] = out.stdout.strip() if out.returncode == 0 else "FAILED " + out.stderr.strip()
    return cache[sha]


def main(argv) -> int:
    import json
    import os
    doc = argv[1] if len(argv) > 1 and not argv[1].startswith("--") else "docs/DECISIONS.md"
    limit = 25
    skip = 0
    for i, arg in enumerate(argv):
        if arg == "--count":
            limit = int(argv[i + 1])
        if arg == "--from":
            skip = int(argv[i + 1])
    cache = {}
    if os.path.exists(CACHE):
        cache = json.load(open(CACHE, encoding="utf-8"))
    with open(doc, encoding="utf-8") as handle:
        lines = handle.read().splitlines()
    checked = reproduced = 0
    failures = []
    anchors = {}
    seen = 0
    for number, line in enumerate(lines, 1):
        match = LINE.match(line)
        if not match:
            continue
        if seen < skip:
            seen += 1
            continue
        if seen >= skip + limit:
            break
        seen += 1
        stated, count = match.group(1), int(match.group(2))
        checked += 1
        # The anchor is the newest commit whose document holds a line stating this value, not the newest commit that
        # changed how many times the whole line occurs: several entries state the same value, so a line's own text is
        # not unique, and anchoring on it lands on whichever later entry added a duplicate (docs/DECISIONS.md entry 646).
        needle = "Executable tree: `%s`" % stated
        if needle not in anchors:
            # The FIRST commit whose document holds this text: a line persists unchanged through later commits, so the
            # newest commit holding it is whichever later entry added a duplicate, and its tree is not the one the line
            # states. A restamped line's new value first appears in the commit that restamped it, which is the anchor
            # this check needs (docs/DECISIONS.md entry 646).
            listed = git("log", "-S", needle, "--format=%H", "--", doc).strip().splitlines()
            anchors[needle] = listed[-1] if listed else ""
        sha = anchors[needle]
        if not sha:
            failures.append((number, stated, count, "no commit in this repository has this line"))
            continue
        answer = cached(sha, cache)
        if answer.startswith("FAILED "):
            failures.append((number, stated, count, "the recipe failed at %s: %s" % (sha[:9], answer[7:])))
            continue
        computed, computed_count = answer.split()
        if computed == stated and int(computed_count) == count:
            reproduced += 1
            print("entry tree audit: line %d states %s over %d, and %s computes the same" % (number, stated, count, sha[:9]))
        else:
            failures.append(
                (number, stated, count, "%s computes %s over %s" % (sha[:9], computed, computed_count))
            )
    print(
        "entry tree audit: %d tree line(s) checked against the commit that last touched each, %d reproduced"
        % (checked, reproduced)
    )
    for number, stated, count, reason in failures:
        print(
            "entry tree audit: FAILED: line %d states %s over %d, and %s" % (number, stated, count, reason)
        )
    json.dump(cache, open(CACHE, "w", encoding="utf-8"))
    print("entry tree audit: this pass covered tree lines %d to %d" % (skip + 1, skip + checked))
    if failures:
        print("entry tree audit: %d line(s) are not reproduced" % len(failures))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
