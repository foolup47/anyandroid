#!/usr/bin/env python3
"""Every entry says where its cold gate is, or declares that it is owed.

The defect this exists for: two bundles in a row were cut with a cold pass that existed only in a message to the person
who asked for it, and the entry a reader opens said nothing about it. A sentence I have to remember to write is a
sentence I will forget, so the record is checked instead of remembered.

The first version of this check was wrong in the way that matters: it accepted any entry that mentioned a cold pass near
the word "owed", so a paragraph about the checker satisfied it. Both branches are now explicit and matched per line:

* a line naming a cold log path and a line number, e.g. `/tmp/cold397.log line 3854`;
* a line that begins with the fixed declaration `Cold gate: owed -` and says why.

The checker prints which branch matched for every entry it checks, so a reader of its output can see it did work rather
than trusting a summary line (docs/DECISIONS.md entry 400).

Entries written before this check existed are not rewritten - entries are append-only - so the check starts at the entry
that introduced it, and that boundary is a constant here rather than a memory.
"""
import re
import sys

FIRST_CHECKED = 397
DOC = "docs/DECISIONS.md"

HEADING = re.compile(r"^## (\d+)\. ", re.M)
# The path is usually written inside backticks, so a closing backtick between the path and the words "line N" is part of
# the shape rather than a mismatch.
# The line has to be the declaration itself, beginning with the words `Cold gate`, and to hold the path and the line
# number: a paragraph that quotes a path in passing is not a declaration, which is the defect this check was rewritten
# for (docs/DECISIONS.md entry 400).
NAMED = re.compile(r"^\s*(?:\*\*)?Cold gate(?::|\*\*)?[^\n]*?/tmp/cold[\w.-]*\.log`?\s+line\s+\d+", re.M)
OWED_PREFIX = "Cold gate: owed -"
OWED = re.compile(r"^\s*" + re.escape(OWED_PREFIX), re.M)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DOC
    text = open(path).read()
    heads = list(HEADING.finditer(text))
    if not heads:
        print("entry cold gate: %s defines no entry, so nothing can be checked" % path)
        return 1
    problems = []
    checked = 0
    for index, head in enumerate(heads):
        number = int(head.group(1))
        if number < FIRST_CHECKED:
            continue
        end = heads[index + 1].start() if index + 1 < len(heads) else len(text)
        body = text[head.start() : end]
        checked += 1
        named = NAMED.search(body)
        if named:
            print("entry cold gate: entry %d names its cold pass: %s" % (number, named.group(0).strip()))
            continue
        if OWED.search(body):
            print("entry cold gate: entry %d declares its cold pass owed" % number)
            continue
        problems.append(number)
    for number in problems:
        print(
            "entry cold gate: entry %d says neither where its cold pass is nor, on a line beginning '%s', that it is owed"
            % (number, OWED_PREFIX)
        )
    if problems:
        print(
            "entry cold gate: %d of %d checked entry(s) say nothing about a cold pass"
            % (len(problems), checked)
        )
        return 1
    print(
        "entry cold gate: %d entry(s) checked from %d on, each names its cold pass or declares it owed"
        % (checked, FIRST_CHECKED)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
