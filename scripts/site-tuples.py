#!/usr/bin/env python3
"""Turn a patch-site list into parsed (offset, length) tuples, one per line, sorted.

Why this exists rather than a `sed` chain: the comparison between the loader's site list and the pinned one is a claim about a
multiset of parsed numbers, and text rewriting only approximates it. A `sed` that pads `0x` cannot represent offset 0 without
turning a well-formed `0x000` into a bare `0x`, and it has to know every spelling a host might write. Parsing has no such
surface: `0x000`, `0X000` and `0` are the same number, a carriage return or a tab is whitespace, and duplicates stay duplicates
because the output is a sorted list rather than a set (docs/DECISIONS.md entry 545).
"""
import sys


class Unreadable(Exception):
    """A row that is neither blank nor a comment and does not parse as exactly two numbers."""


def tuples(path: str) -> list[tuple[int, int]]:
    """Every row as (offset, length), or an error naming the row that is not one.

    Fails closed on purpose: a parser that skips what it cannot read makes the comparison weaker than the text diff it replaced,
    because two lists can then compare equal while both contain rows nobody could read. Blank lines and `#` comments are the only
    things allowed to carry no numbers (docs/DECISIONS.md entry 545).
    """
    out: list[tuple[int, int]] = []
    with open(path, errors="replace", encoding="utf-8") as handle:
        for number, line in enumerate(handle, start=1):
            stripped = line.strip()
            if not stripped or stripped.startswith("#"):
                continue
            parts = stripped.split()
            if len(parts) != 2:
                raise Unreadable(
                    f"{path}:{number}: a row has {len(parts)} field(s) and a patch site is an offset and a length: {stripped!r}"
                )
            try:
                out.append((int(parts[0], 16), int(parts[1], 10)))
            except ValueError:
                raise Unreadable(
                    f"{path}:{number}: a row is not an offset and a length: {stripped!r}"
                ) from None
    return sorted(out)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("site-tuples: usage: site-tuples.py FILE", file=sys.stderr)
        return 2
    try:
        rows = tuples(argv[1])
    except Unreadable as why:
        print(f"site-tuples: {why}", file=sys.stderr)
        return 1
    for offset, length in rows:
        print(f"{offset:#x} {length}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
