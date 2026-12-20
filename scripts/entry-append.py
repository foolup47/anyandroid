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

# The closing line carries the whole recipe, not the command alone: entry 616 fixed the script's printed message and left
# this line bare, so a reader who stopped at the last sentence of an entry still got a number they could not reproduce
# (docs/DECISIONS.md entry 617).
CLOSING = (
    'Executable tree: `TREEHASH` over TREEFILES files, by `python3 scripts/entry-tree-recipe.py HEAD`, which hashes each committed blob that `git ls-tree -r HEAD` names and leaves out docs/DECISIONS.md (the file that carries the entry cannot certify the hash it states). It reads the commit rather than the checkout, so a Windows checkout whose line endings differ computes the same value (docs/DECISIONS.md entry 646); recomputed by `scripts/entry-tree-hash.py`.\n'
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
    text = open(path, encoding="utf-8").read().rstrip("\n")
    text += "\n\n" + "\n".join(kept).rstrip("\n") + "\n\n" + CLOSING
    open(path, "w", encoding="utf-8", newline="\n").write(text)
    print("entry-append: the entry is appended and the closing block is written once")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
