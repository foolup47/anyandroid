#!/usr/bin/env python3
"""Write one entry of docs/DECISIONS.md to its own file, byte for byte (docs/DECISIONS.md entry 731).

Why this exists: the entry file shipped with a cut has been extracted by hand every time, and a hand extraction is how 725's
file came out one line short - the final Executable tree line - which costs a pass to notice and nothing to get right. This
script takes the entry number and the path to write, finds the block that starts at `## <n>.`, and writes it to the next
`## ` heading or to the end of the file, whichever comes first.

It refuses rather than writing an empty file: a number the document does not have is an error, and so is a block that is
empty. It prints the path and the number of lines it wrote, so a caller can see the size of what it shipped.
"""
import sys


def main() -> int:
    if len(sys.argv) != 3:
        print("entry-extract: usage: scripts/entry-extract.py <entry number> <output path>", file=sys.stderr)
        return 2
    number, path = sys.argv[1], sys.argv[2]
    text = open("docs/DECISIONS.md", encoding="utf-8").read()
    start = text.find("\n## %s." % number)
    if start < 0:
        print("entry-extract: docs/DECISIONS.md has no entry %s" % number, file=sys.stderr)
        return 1
    start += 1
    following = text.find("\n## ", start + 1)
    body = text[start:] if following < 0 else text[start : following + 1]
    if not body.strip():
        print("entry-extract: entry %s is empty, so there is nothing to write" % number, file=sys.stderr)
        return 1
    with open(path, "w", encoding="utf-8") as handle:
        handle.write(body)
    print("entry-extract: %s, %d line(s)" % (path, body.count("\n")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
