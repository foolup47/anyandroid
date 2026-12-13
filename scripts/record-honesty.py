#!/usr/bin/env python3
"""Strings the record must not contain, and strings it must, checked by a machine rather than by reading.

    scripts/record-honesty.py [--strict]

Twice in two days an entry quoted a string that no run produced, and in both cases the paragraph doing the correcting
repeated the same string (docs/DECISIONS.md entries 344 and 346). Reading one's own prose is not a check. This is: a
short list of pairs, each a string that must appear in the tree zero times and, where one exists, the string that
replaced it, which must appear at least once.

A pair is added when a quote turns out to be invented, and removed only by an entry that says why.
"""

import sys
from pathlib import Path

DECISIONS = Path("docs/DECISIONS.md")

# (must not appear, must appear instead or None, why)
PAIRS = [
    (
        "SOMETHING-ELSE-ENTIRELY __errno_location",
        "SOMETHING-ELSE-ENTIRELY`",
        "the hand-written alias mutation of entry 343, replaced by the string the repo agent's mutation produced (346)",
    ),
]


def main():
    strict = "--strict" in sys.argv[1:]
    text = DECISIONS.read_text(encoding="utf-8", errors="replace")
    defects = []
    for absent, present, why in PAIRS:
        count = text.count(absent)
        if count:
            defects.append(f"docs/DECISIONS.md contains {count} copy(ies) of a string no run produced: {absent} - {why}")
        if present is not None and present not in text:
            defects.append(f"docs/DECISIONS.md does not contain the string that replaced it: {present} - {why}")

    for defect in defects:
        print(f"record honesty: {defect}")
    if defects:
        print(f"record honesty: {len(defects)} defect(s) in {len(PAIRS)} checked pair(s)")
    else:
        print(f"record honesty: {len(PAIRS)} pair(s) checked, no invented quote in the record")
    return 1 if strict and defects else 0


if __name__ == "__main__":
    sys.exit(main())
