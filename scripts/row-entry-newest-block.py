#!/usr/bin/env python3
"""Refuse a change above the newest entry's heading unless that entry declares the amendment (docs/DECISIONS.md entry 796).

Two cuts in a row, a global string replace matched the first occurrence in the file instead of the occurrence inside the block
being written, and edited an older entry's count. The history row catches the removal after the fact and says the entries do
not quote it; it cannot say which entry was hit, and it does not look at lines that were added above the newest block. This
row is the narrow version: in this commit, every line of docs/DECISIONS.md that changed must sit at or after the newest
entry's heading, unless the newest entry names the entry it amends and quotes the line it replaced.

usage: row-entry-newest-block.py
"""
import re
import subprocess
import sys

HEADING = re.compile(r"^## (\d+)\.")


def main():
    try:
        previous = subprocess.run(["git", "show", "HEAD~1:docs/DECISIONS.md"], capture_output=True,
                                  text=True, encoding="utf-8", check=True).stdout
    except subprocess.CalledProcessError:
        print("entry block: FAILED: there is no HEAD~1 in this clone, so this row cannot see what changed above the newest block and will not report on it")
        return 1
    current = open("docs/DECISIONS.md", encoding="utf-8").read()
    old, new = previous.splitlines(), current.splitlines()
    if old == new:
        print("entry block: the record is unchanged from HEAD~1, so nothing was edited above the newest block")
        return 0

    starts, number = [], 0
    for i, line in enumerate(new):
        m = HEADING.match(line)
        if m:
            starts.append((i, int(m.group(1))))
            number = int(m.group(1))
    if not starts:
        print("entry block: the record has no entry heading, so this row cannot tell which block is newest")
        return 1
    newest_at, newest_number = starts[-1]
    block = "\n".join(new[i] for i in range(newest_at, len(new)))

    # Which entry each old line belongs to, so a failure can name it.
    owner, owner_now = {}, 0
    for i, line in enumerate(old):
        m = HEADING.match(line)
        if m:
            owner_now = int(m.group(1))
        owner[i] = owner_now

    import difflib
    matcher = difflib.SequenceMatcher(a=old, b=new, autojunk=False)
    failures = 0
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal":
            continue
        # A change is above the newest block when its old side starts above the old newest heading, or, for a pure insertion,
        # when it lands above the newest heading in the new file.
        above = (i1 < newest_at) or (tag == "insert" and j1 < newest_at)
        if not above:
            continue
        for i in range(i1, i2):
            text = old[i]
            which = owner.get(i, 0)
            if text in block:
                continue
            if re.search(r"amends entry %d\b" % which, block) and text in block:
                continue
            print("entry block: FAILED: line %d of entry %d changed and entry %d neither quotes it nor declares `amends entry %d`: %s"
                  % (i + 1, which, newest_number, which, text[:110]))
            failures += 1
    if failures:
        print("entry block: %d change(s) above the newest block without a declaration" % failures)
        return 1
    print("entry block: every changed line sits in entry %d, or an older one the entry quotes" % newest_number)
    return 0


if __name__ == "__main__":
    sys.exit(main())
