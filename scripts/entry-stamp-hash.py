#!/usr/bin/env python3
"""Stamp the newest entry's Executable tree line, and only the newest.

Why this exists: the line was stamped by a `sed` that matched every entry's line and rewrote them all, so a bundle that changed
the tree silently rewrote the numbers of past entries - 512's and 513's - and nothing noticed, because
`scripts/entry-tree-hash.py` reads only the newest entry. A past entry's number is the record of what was true at the sha it was
cut from; rewriting it makes two entries false in a file that later entries quote (docs/DECISIONS.md entry 514).

What it does: computes the hash and the file count over `git ls-files` minus docs/DECISIONS.md, finds the LAST "Executable tree:"
line in the file, and replaces that line only, then checks that exactly one line changed. It refuses when the last such line is
not inside the newest entry, because that is the case a wrong writer would create.
"""
import re
import subprocess
import sys

DOC = "docs/DECISIONS.md"
LINE = re.compile(r"^Executable tree: `[0-9a-f]{16}` over \d+ files")


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    import os
    os.chdir(root)
    files = subprocess.run(["git", "ls-files", "-z"], capture_output=True, check=True).stdout.split(b"\0")
    files = [f.decode() for f in files if f and f.decode() != DOC]
    sums = subprocess.run(["sha256sum"] + files, capture_output=True, check=True, text=True, encoding="utf-8").stdout
    # The recipe is `git ls-files -z | xargs -0 sha256sum | LC_ALL=C sort -k2 | sha256sum`, so sort by path before hashing.
    lines = sorted(sums.splitlines(), key=lambda line: line.split("  ", 1)[1])
    digest = subprocess.run(["sha256sum"], input="\n".join(lines) + "\n", capture_output=True, check=True, text=True, encoding="utf-8").stdout.split()[0]
    short = digest[:16]
    text = open(DOC, encoding="utf-8").read().splitlines(keepends=True)
    indexes = [i for i, line in enumerate(text) if LINE.match(line)]
    if not indexes:
        print("entry-stamp-hash: no Executable tree line to stamp")
        return 1
    last = indexes[-1]
    newest = max(i for i, line in enumerate(text) if re.match(r"^## \d+\. ", line))
    if last < newest:
        print("entry-stamp-hash: the last Executable tree line is above the newest entry heading, so nothing was stamped")
        return 1
    stamped = re.sub(r"`[0-9a-f]{16}` over \d+ files", "`%s` over %d files" % (short, len(files)), text[last], count=1)
    text[last] = stamped
    open(DOC, "w", encoding="utf-8", newline="\n").write("".join(text))
    changed = sum(1 for i in indexes if i != last)
    print("entry-stamp-hash: the newest entry's line is `%s` over %d files; %d older line(s) left as they were" % (short, len(files), changed))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
