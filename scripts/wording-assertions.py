#!/usr/bin/env python3
"""How many gate rows assert an exact sentence, and how many of those run on both hosts.

    scripts/wording-assertions.py

A row that greps for an exact line is asserting something about the host it was written on: a count usually survives a
host change and a sentence usually does not. Two red tips in a row came from exactly that - `row-a2-resolve-real.sh`
asserted the Linux spelling of `__errno` after its host guard was removed (entry 340), and the declaration audit built
a key with Windows separators and compared it against a POSIX one (entry 341). This prints the population so the next
red one is a known risk rather than a surprise. It reports; it does not gate.
"""

import re
from pathlib import Path

ROWS = sorted(Path("scripts").glob("row-*.sh"))
GUARD = re.compile(r"^\s*(require_linux|require_windows)\b", re.MULTILINE)
EXACT = re.compile(r'grep\s+-q[a-zA-Z]*F\s+"([^"]+)"')
WORDING = re.compile(r"[A-Za-z]{2,}")


def main():
    guarded, unguarded = [], []
    for row in ROWS:
        text = row.read_text(encoding="utf-8", errors="replace")
        lines = EXACT.findall(text)
        # A line with no digits is a sentence; one with digits is most likely a count, and counts are the kind that
        # survives a host change.
        wording = [line for line in lines if not any(character.isdigit() for character in line) and WORDING.search(line)]
        entry = (row.name, len(lines), wording)
        (guarded if GUARD.search(text) else unguarded).append(entry)

    print(f"wording assertions: {len(ROWS)} row(s): {len(guarded)} carry a host guard, {len(unguarded)} do not")
    print(f"wording assertions: rows with no host guard and at least one exact line without a digit: {sum(1 for _, _, w in unguarded if w)}")
    for name, total, wording in unguarded:
        if not wording:
            continue
        print(f"  {name}: {total} exact line(s), {len(wording)} without a digit")
        for line in wording[:3]:
            print(f"    {line[:110]}")
    print(f"wording assertions: rows with a host guard and at least one such line: {sum(1 for _, _, w in guarded if w)}")


if __name__ == "__main__":
    main()
