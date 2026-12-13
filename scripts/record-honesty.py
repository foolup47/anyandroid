#!/usr/bin/env python3
"""Strings the record must not contain, and strings it must, checked by a machine rather than by reading.

    scripts/record-honesty.py [--strict]

Twice in two days an entry quoted a string that no run produced, and in both cases the paragraph doing the correcting
repeated the same string (docs/DECISIONS.md entries 344 and 346). Reading one's own prose is not a check. This is: a
short list of pairs, each a string that must appear in the tree zero times and, where one exists, the string that
replaced it, which must appear at least once.

A pair is added when a quote turns out to be invented, and removed only by an entry that says why.
"""

import re
import sys
from pathlib import Path

DECISIONS = Path("docs/DECISIONS.md")

# (must not appear as this pattern, must appear instead or None, why)
#
# The first version of this list used the literal "SOMETHING-ELSE-ENTIRELY __errno_location" with a space, and the string
# that was actually in entry 344 carried a backtick before the alias - so the needle never matched and the row passed on
# a file containing the very thing it exists to catch (docs/DECISIONS.md entry 351). A needle written from memory of a
# string matches the memory. These are patterns, taken from the file the defect was in: the marker followed by any of the
# alias spellings, whatever punctuation sits between them.
ALIAS_SPELLINGS = (
    "__errno_location",
    "__sF",
    "__ctype_get_mb_cur_max",
    "__cxa_thread_atexit_impl",
    "strlcpy",
    "strlcat",
    "arc4random",
)
PAIRS = [
    (
        re.compile(r"SOMETHING-ELSE-ENTIRELY[\s`'\"]*(" + "|".join(re.escape(a) for a in ALIAS_SPELLINGS) + ")"),
        "SOMETHING-ELSE-ENTIRELY",
        "the hand-written alias mutation of entry 343, which carried an alias after the marker; the string a run produced ends at the marker (346, corrected in 351)",
    ),
]


def main():
    strict = "--strict" in sys.argv[1:]
    text = DECISIONS.read_text(encoding="utf-8", errors="replace")
    defects = []
    for absent, present, why in PAIRS:
        matches = absent.findall(text) if hasattr(absent, "findall") else []
        if matches:
            defects.append(f"docs/DECISIONS.md contains {len(matches)} copy(ies) of a string no run produced: {matches[0]!r} - {why}")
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
