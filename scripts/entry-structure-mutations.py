#!/usr/bin/env python3
"""Build one modified copy of the decision record per defect scripts/entry-structure.py is meant to refuse.

Why mutations rather than examples: a check that has only ever seen a good document has not been shown to fail for the
reason it names. Each copy here carries exactly one defect, and the row that uses them requires the checker to refuse
every one and to accept the unmodified file.

    scripts/entry-structure-mutations.py docs/DECISIONS.md /tmp/entry-structure

Writes stray.md, gap.md, twice.md, title.md, closer.md and prints one line per copy with the defect it carries.
"""
import os
import re
import sys

HEADING = re.compile(r"^## (\d+)\. ", re.M)


def newest_span(text):
    marks = list(HEADING.finditer(text))
    return marks[-1].start(), len(text)


def section(body, number):
    m = re.search(r"^\*\*%d\. .*?(?=\n\n)" % number, body, re.M | re.S)
    return m.group(0) if m else None


def write(directory, name, text, note):
    path = os.path.join(directory, name + ".md")
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
    print("entry structure mutation %s: %s" % (name, note))
    return path


def main() -> int:
    doc = sys.argv[1] if len(sys.argv) > 1 else "docs/DECISIONS.md"
    out = sys.argv[2] if len(sys.argv) > 2 else "/tmp/entry-structure"
    os.makedirs(out, exist_ok=True)
    text = open(doc, encoding="utf-8").read()
    start, end = newest_span(text)
    newest = text[start:end]

    # 1. The defect that happened: a section written for the newest entry lands inside an old one. The section is the
    # newest entry's last numbered one rather than a fixed number, so this mutation follows the entry it is given.
    numbers = [int(n) for n in re.findall(r"^\*\*(\d+)\. ", newest, re.M)]
    if not numbers:
        print("entry structure mutation stray: the newest entry has no numbered section to move")
        return 1
    # The longest numbered section, not the last: with the sections in order the last one is followed by the generated
    # figures block, `section()` cuts it there, and the copy lands under the checker's 120-character floor - so the mutation
    # pasted nothing the checker could refuse and passed for the wrong reason (docs/DECISIONS.md entry 807).
    candidates = [(len(section(newest, number) or ""), number) for number in numbers]
    candidates = [(length, number) for length, number in candidates if length]
    if not candidates:
        print("entry structure mutation stray: the newest entry's sections could not be read")
        return 1
    length, chosen = max(candidates)
    stray = section(newest, chosen)
    if stray is None:
        print("entry structure mutation stray: the newest entry's longest section could not be read")
        return 1
    # The mutation asserts its own precondition: a copy the checker cannot see is not a mutation, it is a silent no-op.
    FLOOR = 120
    longest = max((len(part) for part in stray.split("\n\n")), default=0)
    if longest < FLOOR:
        print(
            "entry structure mutation stray: FAILED: the longest paragraph in section %d is %d characters, under the "
            "checker's %d floor, so this mutation would paste nothing the checker can refuse" % (chosen, longest, FLOOR)
        )
        return 1
    old = re.search(r"^## 438\. ", text, re.M)
    insert_at = text.index("\n\n", old.end()) + 2
    write(out, "stray", text[:insert_at] + stray + "\n\n" + text[insert_at:], "the newest entry's last section pasted into entry 438")

    # 2. A numbering gap inside the newest entry: the second section renumbered past the last.
    target = 2 if 2 in numbers else numbers[0]
    write(out, "gap", text[:start] + newest.replace("**%d. " % target, "**%d. " % (max(numbers) + 3), 1) + text[end:], "section %d renumbered past the last one" % target)

    # 3. One number used twice inside the newest entry.
    dup = section(newest, numbers[-1])
    write(out, "twice", text[:start] + newest.replace(dup, dup + "\n\n" + dup, 1) + text[end:], "the last section duplicated under its own number")

    # 4. A title that outlives the framing its body carries.
    first_line_end = newest.index("\n")
    retitled = newest[:first_line_end] + " and the spread is wider than the margin" + newest[first_line_end:]
    write(out, "title", text[:start] + retitled + text[end:], "a title word the body never uses")

    # 5. A closer that calls a figure unmeasured while the entry prints one.
    closer = re.search(r"^\*\*What this entry does not establish\.\*\*", newest, re.M)
    if closer is None:
        print("entry structure mutation closer: the newest entry has no closer")
        return 1
    closed = newest[:closer.end()] + " That figure is unmeasured." + newest[closer.end():]
    write(out, "closer", text[:start] + closed + text[end:], "a closer denying a figure the entry prints")
    return 0


if __name__ == "__main__":
    sys.exit(main())
