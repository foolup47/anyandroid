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
# The declaration a cut writes when one of its own commits stated a tree it did not have: the commit, the tree it stated, and
# the tree it actually has. The actual tree is recomputed by this row, so the declaration is checked rather than believed.
# The sentence names both numbers, the tree and the file count, because both have been wrong in a commit's own line and the
# count three times (0c0245c, 1c2b1b1, 7693a82). A declaration that gets either number wrong is refused by the comparison
# below, so this is a declaration with teeth rather than a waiver.
DECLARED = re.compile(r"commit `([0-9a-f]{7,40})`[^.\n]*state[sd] `([0-9a-f]{16})` over (\d+) files and has `([0-9a-f]{16})` over (\d+) files")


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
    # The lines this cut adds, per commit, rather than only the newest entry. Reading only heads[-1] certified a wrong tree
    # hash twice in a row (entries 784 and 785): each commit's own added lines are checked against the recipe at that commit,
    # which is cheap because the recipe reads blobs from the commit and needs no worktree. The range is the last RANGE commits
    # that touch the record; entries older than that are outside this row and the line below says so.
    RANGE = 5
    commits = subprocess.run(
        ["git", "log", "--format=%H", "-n", str(RANGE), "--", "docs/DECISIONS.md"],
        capture_output=True, text=True, encoding="utf-8",
    ).stdout.split()
    if not commits:
        print("entry tree hash: git named no commit that touches docs/DECISIONS.md")
        return 1
    newest = heads[-1]
    newest_block = text[newest.start():]
    newest_number = newest.group(1)
    checked = 0
    # The newest entry by header index, and its own tree line, recomputed. This used to be a five-commit window: a heuristic
    # that aged out from under the record the moment six record-only commits landed, and which then reported the miss against
    # whichever commit had left the window rather than against the entry that was missing the line (docs/DECISIONS.md entry
    # 928). The window is gone. What is required is that the newest entry carries the line and that the line is the recipe's.
    newest_stated = STATED.search(newest_block)
    if not newest_stated:
        print(
            "entry tree hash: entry %s carries no Executable tree: line, and the newest entry is the one that must state its "
            "own tree" % newest_number
        )
        return 1
    head = subprocess.run(["python3", "scripts/entry-tree-recipe.py", "HEAD"], capture_output=True, text=True, encoding="utf-8")
    parts = head.stdout.split()
    if head.returncode != 0 or len(parts) != 2:
        print("entry tree hash: the recipe failed at HEAD: %s" % (head.stderr or head.stdout).strip()[:120])
        return 1
    if newest_stated.group(1) != parts[0] or str(newest_stated.group(2)) != parts[1]:
        print(
            "entry tree hash: entry %s states `%s` over %s files and the recipe at HEAD gives `%s` over %s files"
            % (newest_number, newest_stated.group(1), newest_stated.group(2), parts[0], parts[1])
        )
        return 1
    print(
        "entry tree hash: entry %s states `%s` over %s files, and the recipe at HEAD gives the same value"
        % (newest_number, parts[0], parts[1])
    )
    return 0

    for sha in commits:
        diff = subprocess.run(
            ["git", "diff", "--unified=0", sha + "^", sha, "--", "docs/DECISIONS.md"],
            capture_output=True, text=True, encoding="utf-8",
        ).stdout
        added = [line[1:] for line in diff.splitlines() if line.startswith("+") and not line.startswith("+++")]
        stated = [line for line in added if line.startswith("Executable tree:")]
        if not stated:
            continue
        if len(stated) != 1:
            print("entry tree hash: the commit %s adds %d Executable tree lines to the record, so the cut states more than one" % (sha[:12], len(stated)))
            return 1
        match = STATED.search(stated[0])
        if not match:
            print("entry tree hash: the commit %s adds an Executable tree line this row cannot read: %s" % (sha[:12], stated[0][:80]))
            return 1
        recipe = subprocess.run(
            ["python3", "scripts/entry-tree-recipe.py", sha], capture_output=True, text=True, encoding="utf-8",
        )
        parts = recipe.stdout.split()
        if recipe.returncode != 0 or len(parts) != 2:
            print("entry tree hash: the recipe failed at %s: %s" % (sha[:12], (recipe.stderr or recipe.stdout).strip()[:120]))
            return 1
        if match.group(1) != parts[0] or str(match.group(2)) != parts[1]:
            # A commit in the window whose stated tree is not its own passes only when the newest entry declares it: the commit,
            # the tree it stated and the tree it actually has. The actual tree is recomputed here, so a declaration that names
            # the wrong tree reds - this is a declaration with teeth, not a waiver, and it is the same mechanism as the row that
            # refuses an undeclared change above the newest entry (docs/DECISIONS.md entry 796).
            declared = [d for d in DECLARED.finditer(newest_block) if sha.startswith(d.group(1))]
            if not declared:
                print(
                    "entry tree hash: the commit %s states `%s` over %s files and the recipe gives `%s` over %s files"
                    % (sha[:12], match.group(1), match.group(2), parts[0], parts[1])
                )
                return 1
            d = declared[0]
            if (d.group(2), d.group(3), d.group(4), d.group(5)) != (match.group(1), match.group(2), parts[0], parts[1]):
                print(
                    "entry tree hash: entry %s declares commit %s stated `%s` over %s files and has `%s` over %s files, but the commit states `%s` over %s files and the recipe gives `%s` over %s files"
                    % (newest_number, sha[:12], d.group(2), d.group(3), d.group(4), d.group(5), match.group(1), match.group(2), parts[0], parts[1])
                )
                return 1
            print(
                "entry tree hash: the commit %s stated `%s` over %s files and has `%s` over %s files, which entry %s declares and the recipe confirms"
                % (sha[:12], d.group(2), d.group(3), d.group(4), d.group(5), newest_number)
            )
            checked += 1
            continue
        print("entry tree hash: by the window, the commit %s states `%s` over %s files, and the recipe gives the same value" % (sha[:12], parts[0], parts[1]))
        checked += 1
    if not checked:
        # No commit in the window adds a tree line - five record-only commits can follow a pass commit. That is a different fact
        # from "a commit in the window states a tree it does not have", and the row used to report both as one failure. A bundle
        # is judged on its newest entry, so that is the fallback: the newest entry's own tree line, against the recipe at HEAD,
        # said out loud rather than done quietly (docs/DECISIONS.md entry 796).
        newest_stated = STATED.search(newest_block)
        if not newest_stated:
            print("entry tree hash: neither the last %d commit(s) touching the record nor entry %s states a tree, so this row has nothing to check and will not pass on a silence"
                  % (RANGE, newest_number))
            return 1
        head = subprocess.run(["python3", "scripts/entry-tree-recipe.py", "HEAD"], capture_output=True, text=True, encoding="utf-8")
        parts = head.stdout.split()
        if head.returncode != 0 or len(parts) != 2:
            print("entry tree hash: the recipe failed at HEAD: %s" % (head.stderr or head.stdout).strip()[:120])
            return 1
        if newest_stated.group(1) != parts[0] or str(newest_stated.group(2)) != parts[1]:
            print("entry tree hash: no commit in the last %d states a tree, so this row fell back to entry %s, which states `%s` over %s files, and the recipe at HEAD gives `%s` over %s files"
                  % (RANGE, newest_number, newest_stated.group(1), newest_stated.group(2), parts[0], parts[1]))
            return 1
        print("entry tree hash: no commit in the last %d states a tree, so this row checked entry %s's line instead, and it matches the recipe at HEAD: `%s` over %s files"
              % (RANGE, newest_number, parts[0], parts[1]))
        return 0
    print("entry tree hash: %d commit(s) checked of the last %d that touch docs/DECISIONS.md; entries older than that are outside this row" % (checked, RANGE))
    return 0


if __name__ == "__main__":
    sys.exit(main())
