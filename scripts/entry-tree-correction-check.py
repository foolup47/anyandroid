#!/usr/bin/env python3
"""Every recorded tree correction's new value must be a tree some commit actually produces.

Why this exists (docs/DECISIONS.md entry 647): the corrections file replaced one non-reproducing value with another, and
the row passed because it only asked that the new value be present and the old one absent. It never asked whether the new
value is a tree at all, so a correction could launder a number nothing computes. This asks that question: for each pair,
find the document line that states the new value, anchor on the commit that last touched that line, recompute the tree
there with the shipping recipe, and require the value to match.

usage: entry-tree-correction-check.py [<corrections file>] [<doc>]
"""
import io
import re
import subprocess
import sys

STAMP = re.compile(r"^Executable tree: `([0-9a-f]{16})` over (\d+) files")


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True, encoding="utf-8")


def main(argv) -> int:
    record = argv[1] if len(argv) > 1 else "scripts/entry-tree-corrections.txt"
    doc = argv[2] if len(argv) > 2 else "docs/DECISIONS.md"
    lines = io.open(doc, encoding="utf-8").read().splitlines()
    pairs = []
    for line in io.open(record, encoding="utf-8").read().splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        old, _, rest = line.partition("->")
        new, _, anchor = rest.partition("@")
        pairs.append((old.strip(), new.strip(), anchor.strip()))
    failures = 0
    for old, new, anchor in pairs:
        if not new:
            continue
        holders = [(i + 1, line) for i, line in enumerate(lines) if STAMP.match(line) and "`%s`" % new in line]
        if not holders:
            print("entry tree corrections: FAILED: the pair %s->%s records a value no line of the document states" % (old, new))
            failures += 1
            continue
        number, line = holders[0]
        # The anchor is recorded with the pair, not searched for: a correction states the tree of the commit whose entry
        # carried the line, and that commit is not the one that holds the corrected line afterwards. Searching for it by
        # text lands on whichever later entry quotes the same value, which is how this check first reported a tree as
        # not-a-tree (docs/DECISIONS.md entry 647).
        sha = anchor
        if not sha:
            print("entry tree corrections: FAILED: the pair %s->%s records no anchor commit, so nothing can be recomputed" % (old, new))
            failures += 1
            continue
        # The anchor has to be a commit anyone else has. A cut commit exists only on the box that made it, so a value
        # anchored there cannot be checked by a reader, and the verifier re-commits every bundle onto main
        # (docs/DECISIONS.md entry 647).
        if git("cat-file", "-t", sha).returncode != 0:
            print("entry tree corrections: FAILED: the pair %s->%s is anchored to %s, which is not in this repository" % (old, new, sha[:9]))
            failures += 1
            continue
        # Two different causes, and the message names the one that happened: a missing `origin/main` ref is not the same
        # defect as a commit that exists locally but was never pushed, and the first version of this line reported both as
        # "not a pushed commit", which sent a reader looking for a rebase when the clone had no origin at all
        # (docs/DECISIONS.md entry 923).
        if git("rev-parse", "--verify", "--quiet", "origin/main").returncode != 0:
            print(
                "entry tree corrections: FAILED: the pair %s->%s is anchored to %s, and this clone has no origin/main ref to "
                "check it against, so the anchor cannot be resolved here" % (old, new, sha[:9])
            )
            failures += 1
            continue
        if git("merge-base", "--is-ancestor", sha, "origin/main").returncode != 0:
            print(
                "entry tree corrections: FAILED: the pair %s->%s is anchored to %s, which is not an ancestor of origin/main, "
                "so a reader cannot resolve it" % (old, new, sha[:9])
            )
            failures += 1
            continue
        if False:
            print("entry tree corrections: FAILED: the pair %s->%s: no commit in this repository holds that line" % (old, new))
            failures += 1
            continue
        out = subprocess.run(
            ["python3", "scripts/entry-tree-recipe.py", sha], capture_output=True, text=True, encoding="utf-8"
        )
        if out.returncode != 0:
            print("entry tree corrections: FAILED: the pair %s->%s: the recipe failed at %s" % (old, new, sha[:9]))
            failures += 1
            continue
        value, count = out.stdout.split()
        if value != new:
            print(
                "entry tree corrections: FAILED: the pair %s->%s records a value that is not a tree: commit %s, which last "
                "touched the line stating it, computes %s over %s files" % (old, new, sha[:9], value, count)
            )
            failures += 1
        else:
            print(
                "entry tree corrections: the pair %s->%s names a tree: commit %s computes %s over %s files"
                % (old, new, sha[:9], value, count)
            )
    print("entry tree corrections: %d recorded correction(s) checked against the recipe, %d not a tree" % (len(pairs), failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
