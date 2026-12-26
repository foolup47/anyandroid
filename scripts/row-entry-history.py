#!/usr/bin/env python3
"""Refuse a change to an entry above the newest block that the new entries do not quote verbatim (docs/DECISIONS.md entry 550).

Entry 550 records the defect this row exists for: a stamping step that replaced on a value instead of a position wrote a
tree hash into an older entry's prose, so a sentence about entry 548's defect came to carry a hash that did not exist
when 548 was written. It was closed by a sentence, and it recurred in the 637/638 cut - this time by hand, by a global
replacement over the file - which is the argument for a row rather than another sentence.

What the row requires: between the previous commit and this tree, no line above the newest entry block may change unless
the new entries quote it. An appended entry adds lines and removes none, so it passes. An edit to an old entry passes only
when the entry that edits it quotes the sentence it replaces, which is the convention the entries already follow. The
newest block is exempt, because the stamp writes the tree line there.

usage: row-entry-history.py
"""
import difflib
import re
import subprocess
import sys

HEADING = re.compile(r"^## \d+\.")


def newest_start(lines):
    start = 0
    for i, line in enumerate(lines):
        if HEADING.match(line):
            start = i
    return start


def main():
    try:
        previous = subprocess.run(
            ["git", "show", "HEAD~1:docs/DECISIONS.md"],
            capture_output=True, text=True, encoding="utf-8", check=True).stdout
    except subprocess.CalledProcessError:
        # A shallow clone cannot answer this question, and "skipped" reads as "nothing to see" when it means "no verdict".
        # A bundle from such a clone is not evidence (docs/DECISIONS.md entry 796).
        print("entry history: FAILED: there is no HEAD~1 in this clone, so this row cannot see what changed above the newest block and will not report on it")
        return 1
    with open("docs/DECISIONS.md", encoding="utf-8") as f:
        current = f.read()
    old, new = previous.splitlines(), current.splitlines()
    if old == new:
        print("entry history: the entries are unchanged from HEAD~1, so nothing above the newest block moved")
        return 0
    exempt_from = newest_start(old) + 1
    matcher = difflib.SequenceMatcher(a=old, b=new, autojunk=False)
    added = set()
    removed = []
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag in ("insert", "replace"):
            added.update(new[j1:j2])
        if tag in ("delete", "replace"):
            removed.extend((i + 1, old[i]) for i in range(i1, i2))
    # A line counts as quoted when it appears as a line of the new entries, or inside one of them: the convention is to
    # quote the old sentence and state the replacement, and a quote inside a paragraph is the same act.
    # `exempt_from` is the first line of the newest block in the old file, so the lines this row is about are the ones
    # BELOW that number: everything above the newest block. The first version had this the other way round and reported
    # "0 line(s) changed" for every tree, which is the defect this row exists to catch, one level up.
    unquoted = [(n, text) for n, text in removed
                if n < exempt_from and not any(text.strip() and text.strip() in line for line in added)]
    if unquoted:
        # What this row compares is `git show HEAD~1:docs/DECISIONS.md` against the working file, so it cannot know
        # whether an entry was pushed: the sentence says what was checked (docs/DECISIONS.md entry 703).
        print("entry history: FAILED: %d line(s) above the newest entry block changed and the new entries do not quote "
              "them, so an entry above the newest block was edited without saying so" % len(unquoted))
        for n, text in unquoted[:10]:
            print("entry history:   line %d was: %s" % (n, text[:140]))
        return 1
    above = [1 for n, _ in removed if n < exempt_from]
    print("entry history: %d line(s) above the newest entry block changed, and every one is quoted by the new entries" % len(above))
    return 0


if __name__ == "__main__":
    sys.exit(main())
