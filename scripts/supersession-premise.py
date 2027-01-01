#!/usr/bin/env python3
"""A supersession's first field must name the entry whose block carries the line it excuses.

Why: every other check the supersession pass makes is about the correction - that the new line is in the log, that the
successor quotes it, that the row ran - and none of them asks whether the entry named first is the entry the old line lives
in. A declaration naming the wrong entry passes all of them, because the old line is looked up under the entry named and a
line that lives elsewhere is simply not found, which reads as the line having left the log: exactly what the declaration
wants (docs/DECISIONS.md entry 924).

usage: supersession-premise.py [--declared FILE] [--exceptions FILE]
"""
import importlib.util
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DOC = os.path.join(ROOT, "docs", "DECISIONS.md")
DECLARED = os.path.join(ROOT, "scripts", "entry-block-supersessions.txt")
EXCEPTIONS = os.path.join(ROOT, "scripts", "entry-block-supersession-premise-exceptions.txt")


def entries_in(text):
    import re
    starts = [(m.start(), int(m.group(1))) for m in re.finditer(r"(?m)^## (\d+)\.", text)]
    found = {}
    for position, (start, number) in enumerate(starts):
        end = starts[position + 1][0] if position + 1 < len(starts) else len(text)
        found[number] = text[start:end]
    return found


def main() -> int:
    found = entries_in(open(DOC, encoding="utf-8").read())
    declared = open(DECLARED, encoding="utf-8").read().splitlines()
    exceptions = set()
    if os.path.exists(EXCEPTIONS):
        for line in open(EXCEPTIONS, encoding="utf-8"):
            if line.startswith("#") or not line.strip():
                continue
            fields = line.rstrip("\n").split("\t")
            exceptions.add((fields[0].strip(), fields[1].strip() if len(fields) > 1 else ""))
    defects = 0
    checked = 0
    for line in declared:
        if line.startswith("#") or not line.strip():
            continue
        fields = line.split("\t")
        if len(fields) < 5:
            print("supersession premise: FAILED: a declaration has %d field(s) rather than five: %s" % (len(fields), line[:80]))
            defects += 1
            continue
        old_entry, new_entry, _, old_line, new_line = fields[0], fields[1], fields[2], fields[3], fields[4]
        if new_line.strip() == "none":
            continue
        try:
            old_n = int(old_entry)
        except ValueError:
            print("supersession premise: FAILED: %s is not an entry number" % old_entry)
            defects += 1
            continue
        checked += 1
        if old_n in found and old_line.strip() in found[old_n]:
            continue
        key = (old_entry, old_line.strip())
        if key in exceptions:
            continue
        print(
            "supersession premise: FAILED: the declaration %s names entry %s, and entry %s's block does not carry the line it "
            "excuses: %s" % (key, old_entry, old_entry, old_line.strip()[:90])
        )
        defects += 1
    if checked == 0:
        print("supersession premise: FAILED: no declaration was checked, so this row compared nothing")
        defects += 1
    if defects:
        print("supersession premise: %d failure(s)" % defects)
        return 1
    print("supersession premise: %d declaration(s) name an entry that carries the line they excuse" % checked)
    return 0


if __name__ == "__main__":
    sys.exit(main())
