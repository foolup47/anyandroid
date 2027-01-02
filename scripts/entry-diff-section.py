#!/usr/bin/env python3
"""Rewrite one entry's diff sentence from `git diff --numstat`, scoped to that entry and refusing anything else.

Why it exists: the diff section was written by hand and by ad-hoc scripts, and a fill that searched the document for
`**8. The diff, as files and line counts.**` rewrote the first one it found - an entry hundreds of numbers above the newest -
instead of the entry being cut. It happened twice in one afternoon, and both times the only reason it did not ship is
`scripts/record-edit-guard.py` saying an edit had landed inside a landed entry. A guard that always fires hides the defect it
catches, so the fill itself is the thing that has to be scoped (docs/DECISIONS.md entry 940).

usage: entry-diff-section.py <entry number> [--base <commit>]

The entry must be the newest one in the document, its heading must appear exactly once, and its diff sentence must appear
exactly once inside that entry's own region. Any of those failing is a refusal and nothing is written: a fill that falls back
to the first match in the document is the defect this replaces.
"""
import re
import subprocess
import sys

DOC = "docs/DECISIONS.md"
SENTENCE = re.compile(r"\*\*(\d+)\. The diff, as files and line counts\.\*\*")
HEADING = re.compile(r"^## (\d+)\. ", re.M)


def die(message):
    print("entry-diff-section: FAILED: %s" % message)
    raise SystemExit(1)


def main():
    # The option and its value are read as a pair. The first version filtered every `--` argument out of the list and then
    # took the next one as the entry number, so `--base <commit>` arrived as two positionals and the documented option was
    # refused by the parser that documented it (docs/DECISIONS.md entry 940).
    usage = __doc__.strip().split("\n\n")[-1]
    number, base, argv, at = None, None, sys.argv[1:], 0
    while at < len(argv):
        if argv[at] == "--base":
            if at + 1 >= len(argv):
                print("entry-diff-section: FAILED: --base needs a commit")
                print(usage)
                return 2
            base = argv[at + 1]
            at += 2
            continue
        if argv[at].startswith("--") or not argv[at].isdigit() or number is not None:
            print(usage)
            return 2
        number = int(argv[at])
        at += 1
    if number is None:
        print(usage)
        return 2

    text = open(DOC, encoding="utf-8").read()
    headings = [(m.start(), int(m.group(1))) for m in HEADING.finditer(text)]
    if not headings:
        die("the document carries no entries")
    if headings[-1][1] != number:
        die("entry %d is not the newest entry; the newest is %d, and a diff section is only ever filled for the entry being "
            "cut" % (number, headings[-1][1]))
    if [n for _, n in headings].count(number) != 1:
        die("entry %d appears more than once, so there is no single region to fill" % number)

    start = headings[-1][0]
    entry = text[start:]
    hits = [m for m in SENTENCE.finditer(entry)]
    if len(hits) != 1:
        die("entry %d carries %d diff sentences, and this fill needs exactly one" % (number, len(hits)))

    if base is None:
        base = subprocess.run(["git", "rev-parse", "HEAD^"], capture_output=True, text=True).stdout.strip()
    numstat = subprocess.run(["git", "diff", "--numstat", base, "HEAD"], capture_output=True, text=True).stdout.strip()
    if not numstat:
        die("the diff against %s is empty, so there is nothing for the section to state" % base)

    parts = []
    for line in numstat.split("\n"):
        added, deleted, path = line.split("\t")
        if added == "-":
            parts.append("`%s` binary, which git reports as bytes rather than lines" % path)
        else:
            parts.append("`%s` %s added, %s deleted" % (path, added, deleted))
    body = ("The diff is taken against %s, the commit this cut sits on: " % base) + "; ".join(parts) + \
        ". That is all %d file(s)." % len(numstat.split("\n"))

    hit = hits[0]
    line_start = hit.start()
    line_end = entry.find("\n", line_start)
    if line_end == -1:
        line_end = len(entry)
    heading = "**%s. The diff, as files and line counts.**" % hit.group(1)
    new_entry = entry[:line_start] + heading + " " + body + entry[line_end:]
    open(DOC, "w", encoding="utf-8").write(text[:start] + new_entry)
    print("entry-diff-section: entry %d now states the diff against %s over %d file(s)" % (number, base, len(parts)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
