#!/usr/bin/env python3
"""Every entry says where its cold gate is, or says it is owed.

The defect this exists for: two bundles in a row were cut with a cold pass that existed only in a message to the person
who asked for it, and the entry a reader opens said nothing about it. A sentence I have to remember to write is a
sentence I will forget, so the record is checked instead of remembered.

An entry satisfies this when its text holds one of:

* a cold log named with a line: `cold` followed by a path and a line number, e.g. `/tmp/cold397.log line 3854`;
* the words that say the cold pass was not run and is owed.

Entries written before this check existed are not rewritten - entries are append-only - so the check starts at the entry
that introduced it, and that boundary is named here rather than left to memory.
"""
import re
import sys

FIRST_CHECKED = 397
DOC = "docs/DECISIONS.md"

HEADING = re.compile(r"^## (\d+)\. ", re.M)
COLD = re.compile(r"cold[^.\n]*?/tmp/cold[\w.-]*\.log line \d+|/tmp/cold[\w.-]*\.log line \d+[^.\n]*?cold", re.I)
OWED = re.compile(
    r"cold (?:gate |pass )?(?:was |is )?not run[^.\n]*owed|owed[^.\n]*cold|no cold pass[^.\n]*owed", re.I
)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DOC
    text = open(path).read()
    heads = list(HEADING.finditer(text))
    problems = []
    checked = 0
    for index, head in enumerate(heads):
        number = int(head.group(1))
        if number < FIRST_CHECKED:
            continue
        end = heads[index + 1].start() if index + 1 < len(heads) else len(text)
        body = text[head.start() : end]
        checked += 1
        if COLD.search(body) or OWED.search(body):
            continue
        problems.append(number)
    if not heads:
        print("entry cold gate: %s defines no entry, so nothing can be checked" % path)
        return 1
    for number in problems:
        print(
            "entry cold gate: entry %d says neither where its cold pass is nor that it is owed" % number
        )
    if problems:
        print("entry cold gate: %d of %d checked entry(s) say nothing about a cold pass" % (len(problems), checked))
        return 1
    print(
        "entry cold gate: %d entry(s) checked from %d on, each names its cold pass or says it is owed"
        % (checked, FIRST_CHECKED)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
