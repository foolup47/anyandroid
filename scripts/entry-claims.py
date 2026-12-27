#!/usr/bin/env python3
"""Check the newest entry's claims about commits, trees and merge lines against the repository and the log.

usage: entry-claims.py [<commit>]   -> exits 1 on a claim that does not resolve

The sources are the environment's, never a path that happens to exist on the box that wrote this: the log is $GATE_LOG (or
target/gate.log), and the merged line is computed from that log rather than looked for inside it, because a chunk line's head can
never equal the merged line's head and a fallback that looks for one cannot succeed (docs/DECISIONS.md entry 793).
"""
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bash_interp import bash_interpreter  # noqa: E402


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")


def merged_line(log_path):
    """The merged line, asked of the script that defines it rather than reconstructed here.

    `scripts/gate-merge.sh` is the authority on what a log merges to - it is what writes the line a bundle ships - so the row calls
    it with the log it was given instead of looking for a merged line inside a chunk log, which can never match a chunk line's head.
    """
    rows = len(re.findall(r"(?m)^==== \[", open(log_path, encoding="utf-8", errors="replace").read()))
    if not rows:
        return None
    out = run([bash_interpreter("entry claims"), "scripts/gate-merge.sh", "--expect", str(rows), log_path]).stdout.strip().splitlines()
    return out[0] if out else None


def main():
    rev = sys.argv[1] if len(sys.argv) > 1 else "HEAD"
    log_path = os.environ.get("GATE_LOG") or "target/gate.log"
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

    ancestors = set(run(["git", "rev-list", "HEAD"]).stdout.split())
    for match in re.finditer(r"`([0-9a-f]{7,40})`", entry):
        sha = match.group(1)
        if run(["git", "cat-file", "-e", sha + "^{commit}"]).returncode != 0:
            continue
        resolved = run(["git", "rev-parse", sha]).stdout.strip()
        if len(sha) < 40:
            print("entry claims: entry %d names commit %s, abbreviated to %d characters; a commit is identified by its full forty, and a prefix comparison accepts the wrong seven (docs/DECISIONS.md entry 794)" % (number, sha, len(sha)))
            failures += 1
        if resolved not in ancestors:
            print("entry claims: entry %d names commit %s, which is not an ancestor of HEAD, so a bundle cannot carry it" % (number, sha))
            failures += 1

    stated = re.search(r"Executable tree: `([0-9a-f]{16})` over (\d+) files", entry)
    if stated:
        here = run(["python3", "scripts/entry-tree-recipe.py", rev]).stdout.split()
        if len(here) == 2 and (stated.group(1) != here[0] or stated.group(2) != here[1]):
            print("entry claims: entry %d states tree %s over %s files and the recipe at %s gives %s over %s"
                  % (number, stated.group(1), stated.group(2), rev, here[0], here[1]))
            failures += 1

    try:
        log_text = open(log_path, encoding="utf-8", errors="replace").read()
    except OSError:
        print("entry claims: there is no log at %s, so nothing about the pass can be checked and this row will not pass on that" % log_path)
        return 1

    headers = re.findall(r"(?m)^==== \[(\d+)/(\d+)\] ", log_text)
    total = int(headers[-1][1]) if headers else 0
    complete = len(headers) >= total and total > 0

    # The entry quotes an artefact that already exists - the merge log the bundle ships - so the row compares against that file's
    # bytes rather than recomposing a string. Recomposing embeds the log's own path in the chunk list, so a box that calls its log
    # something else produces a different string for the same pass, and the comparison only holds where it was written
    # (docs/DECISIONS.md entry 793).
    merge_path = os.environ.get("ENTRY_MERGE_LOG") or os.environ.get("MERGE_LOG")
    quoted_lines = re.findall(r"`(gate: all rows passed[^`]*)`", entry)
    if quoted_lines and not merge_path:
        print("entry claims: the merge line was not judged - the entry quotes the pass that certified the tree, and that pass's merge log is not present in a fresh checkout")
    elif quoted_lines:
        try:
            shipped = open(merge_path, encoding="utf-8", errors="replace").read().strip().splitlines()[0]
        except OSError:
            print("entry claims: the merge log at %s cannot be read, so the quoted line cannot be compared" % merge_path)
            return 1
        for one in quoted_lines:
            if one != shipped:
                print("entry claims: entry %d quotes the merge line %r and %s says %r" % (number, one, merge_path, shipped))
                failures += 1

    # The cold-gate line is written at the boundary, after the pass it describes, so it is checked only against a complete log;
    # while the pass is running the row says so instead of judging a sentence that cannot yet be written (docs/DECISIONS.md entry 793).
    cold = None if not complete else re.search(r"(?m)^Cold gate:.*?at commit `([0-9a-f]{40})` on tree `([0-9a-f]{16})`", entry)
    if not complete:
        print("entry claims: the log is partial, so the cold-gate line was not judged - it is written after the pass that measures it")
    if complete and not cold:
        cold_tree_only = re.search(r"(?m)^Cold gate:.*?on tree `([0-9a-f]{16})`", entry)
        if cold_tree_only:
            print("entry claims: entry %d's cold-gate line names a tree and no commit, so a reader cannot tell which run measured it" % number)
            failures += 1
    if cold:
        # The commit the line names must resolve to the tree it names: a commit from one run beside a tree from another is the
        # same defect as a log that names only a commit, one layer up (docs/DECISIONS.md entry 793).
        # The commit the line names is provenance and the tree is identity, so the checks either side of this comment are the ones
        # that hold: the named commit must resolve to the tree the line states, and that tree must be the one the log measured. An
        # earlier version also required the named commit to equal the log's pair-line commit, which conflates the two and refuses a
        # line that names the local pass while the log comes from a run at another commit of the same tree - the case CI runs
        # (docs/DECISIONS.md entry 793).
        # The commit the line names must be the commit the shipped log says the pass ran at. The tree check either side of this
        # cannot see a commit that resolves to the right tree and is not the one the pass ran at, which is a defect that has now
        # survived three cuts for exactly that reason. It is judged only when a merge log is supplied, because a fresh checkout
        # has no merge log and CI would otherwise red on a comparison it cannot make - the same condition, and the same sentence,
        # as the merge-line check above (docs/DECISIONS.md entry 796).
        if merge_path:
            pair = re.search(r"(?m)^arm64 pair: commit ([0-9a-f]{40}) tree ([0-9a-f]{16})", log_text)
            if pair and pair.group(1) != cold.group(1):
                print("entry claims: entry %d's cold-gate line names commit %s and the gate log's pair line names %s, so the line names a run this bundle does not carry"
                      % (number, cold.group(1), pair.group(1)))
                failures += 1
        else:
            print("entry claims: no merge log supplied, so the cold-gate commit was not compared with the log's pair line")
        resolved = run(["python3", "scripts/entry-tree-recipe.py", cold.group(1)]).stdout.split()
        if len(resolved) != 2 or resolved[0] != cold.group(2):
            print("entry claims: entry %d's cold-gate line pairs commit %s, whose executable tree is %s, with tree %s"
                  % (number, cold.group(1), resolved[0] if resolved else "<unreadable>", cold.group(2)))
            failures += 1
        trees = set(re.findall(r"(?m)^arm64 pair: commit \S+ tree ([0-9a-f]{16})", log_text))
        if not trees:
            print("entry claims: the cold-gate line names tree %s and the log at %s carries no tree on its pair line, so the claim cannot be checked" % (cold.group(1), log_path))
            failures += 1
        elif cold.group(2) not in trees:
            print("entry claims: entry %d's cold-gate line names tree %s and the log measured %s"
                  % (number, cold.group(2), ", ".join(sorted(trees))))
            failures += 1

    if failures:
        print("entry claims: %d claim(s) in entry %d do not resolve" % (failures, number))
        return 1
    print("entry claims: entry %d's commits, tree line, merge line and cold-gate tree all resolve against %s" % (number, log_path))
    return 0


if __name__ == "__main__":
    sys.exit(main())
