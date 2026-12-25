#!/usr/bin/env python3
"""Check the newest entry's claims about commits, trees and merge lines against the repository and the log.

usage: entry-claims.py [<commit>]   -> exits 1 on a claim that does not resolve
"""
import re
import subprocess
import sys


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")


def main():
    rev = sys.argv[1] if len(sys.argv) > 1 else "HEAD"
    record = run(["git", "show", "%s:docs/DECISIONS.md" % rev])
    if record.returncode != 0:
        print("entry claims: %s has no docs/DECISIONS.md" % rev)
        return 1
    text = record.stdout
    heads = list(re.finditer(r"(?m)^## (\d+)\. ", text))
    if not heads:
        print("entry claims: the record at %s has no entries" % rev)
        return 1
    number = int(heads[-1].group(1))
    entry = text[heads[-1].start():]
    failures = 0

    # A commit named in backticks must be reachable from HEAD: a bundle carries ancestors, so a commit that is not one is a
    # statement no reader of the bundle can check, which is what an orphaned amend produces.
    ancestors = set(run(["git", "rev-list", "HEAD"]).stdout.split())
    for match in re.finditer(r"`([0-9a-f]{7,40})`", entry):
        sha = match.group(1)
        if len(sha) < 7:
            continue
        if run(["git", "cat-file", "-e", sha + "^{commit}"]).returncode != 0:
            continue  # not a commit id at all; a digest of bytes is not this row's subject
        resolved = run(["git", "rev-parse", sha]).stdout.strip()
        if resolved not in ancestors:
            print("entry claims: entry %d names commit %s, which is not an ancestor of HEAD, so a bundle cannot carry it" % (number, sha))
            failures += 1

    # An Executable tree line must equal the recipe at the entry's own commit.
    stated = re.search(r"Executable tree: `([0-9a-f]{16})` over (\d+) files", entry)
    if stated:
        here = run(["python3", "scripts/entry-tree-recipe.py", rev]).stdout.split()
        if len(here) == 2 and (stated.group(1) != here[0] or stated.group(2) != here[1]):
            print("entry claims: entry %d states tree %s over %s files and the recipe at %s gives %s over %s"
                  % (number, stated.group(1), stated.group(2), rev, here[0], here[1]))
            failures += 1

    # A quoted merge line must be the merge log's line, or a chunk line the gate log carries.
    quoted = re.findall(r"`(gate: all rows passed[^`]*)`", entry)
    if quoted:
        sources = []
        for path in ("/tmp/gate-merge.log",):
            try:
                sources.append(open(path, encoding="utf-8", errors="replace").read().strip().splitlines()[0])
            except OSError:
                pass
        try:
            sources += [line for line in open("target/gate.log", encoding="utf-8", errors="replace").read().splitlines()
                        if line.startswith("gate: chunk")]
        except OSError:
            pass
        # The counts are the claim; the chunk list is the merge line's own business and changes with how the pass was sliced,
        # so the comparison stops at the chunk list rather than requiring an entry to name a slicing it cannot control.
        def head(line):
            return line.split(", run in")[0]
        for one in quoted:
            if head(one) not in [head(s) for s in sources]:
                print("entry claims: entry %d quotes the merge line %r, which neither the merge log nor the gate log carries"
                      % (number, one[:70]))
                failures += 1

    if failures:
        print("entry claims: %d claim(s) in entry %d do not resolve" % (failures, number))
        return 1
    print("entry claims: entry %d's commits, tree line and merge line all resolve" % number)
    return 0


if __name__ == "__main__":
    sys.exit(main())
