#!/usr/bin/env python3
"""Append one entry to docs/DECISIONS.md, with the closing lines written exactly once.

Why a script: 536 and 538 each ended with the "Executable tree" and "Cold gate" lines twice, because the body was composed with
its closing block and the append step added the block again. The duplication touched no claim, which is exactly why it survived
two bundles - and a habit is fixed at the step that makes it, not in the entries it already produced
(docs/DECISIONS.md entry 539).

The body is read from stdin. Any "Executable tree:" or "Cold gate:" paragraph already in it is dropped, and the closing block is
written once, with the tree hash left as the placeholders `TREEHASH` and `TREEFILES` for the stamping step to fill.
"""
import sys

CLOSING = (
    "Executable tree: `TREEHASH` over TREEFILES files, by `git ls-files -z | xargs -0 sha256sum | LC_ALL=C sort -k2 | "
    "sha256sum`, recomputed by `scripts/entry-tree-hash.py`.\n"
    "\n"
    "Cold gate: owed - the next runs of the `gate-linux` and `gate-windows` jobs on the pushed sha are the CI run's to "
    "report, by the run that lands this entry.\n"
)

def main() -> int:
    body = sys.stdin.read().strip("\n")
    kept = []
    skipping = False
    for line in body.split("\n"):
        if line.startswith("Executable tree:") or line.startswith("Cold gate:"):
            skipping = True
            continue
        if skipping:
            if line.strip() == "":
                skipping = False
            continue
        kept.append(line)
    path = "docs/DECISIONS.md"
    text = open(path).read().rstrip("\n")
    text += "\n\n" + "\n".join(kept).rstrip("\n") + "\n\n" + CLOSING
    open(path, "w").write(text)
    print("entry-append: the entry is appended and the closing block is written once")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
