#!/usr/bin/env python3
"""Every entry a file cites has to exist.

    scripts/entry-citations.py [tree root]

A citation that resolves to nothing is worse than a missing one: it reads as provenance. This tree now says
"docs/DECISIONS.md entry 296" in three files, and 296 was not in the document when those files were pushed, which is
the gap this row exists to close (docs/DECISIONS.md entry 296).

It reads the same file kinds a citation lives in - scripts, workflows, Rust, C and headers - extracts every
`entry N`, `entries N and M`, `entries N to M` it finds, and fails naming file, line and number for each number that
docs/DECISIONS.md does not define. Prose in docs/ other than DECISIONS.md is not scanned: a plan can mention a number
without citing an entry.
"""
import os
import re
import sys

ROOTS = ("scripts", "crates", ".github", "fixtures", "spike")
EXTS = (".sh", ".py", ".rs", ".c", ".h", ".yml", ".yaml", ".toml", ".md")
# `entry 287`, `entries 164 and 165`, `entries 287 to 290`, `entries 84, 86, 93 and 97`.
CITE = re.compile(r"\bentr(?:y|ies)\b((?:[^.\n]{0,80}))")
NUM = re.compile(r"\b(\d{1,3})\b")


def entry_numbers(path):
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    return {int(n) for n in re.findall(r"^## (\d+)\.", text, re.M)}


def citations(root):
    for base in ROOTS:
        for dirpath, dirnames, filenames in os.walk(os.path.join(root, base)):
            dirnames[:] = sorted(d for d in dirnames if d not in ("target", "__pycache__", ".git"))
            for name in sorted(filenames):
                if not name.endswith(EXTS):
                    continue
                path = os.path.join(dirpath, name)
                with open(path, errors="replace", encoding="utf-8") as fh:
                    for lineno, line in enumerate(fh, 1):
                        for m in CITE.finditer(line):
                            tail = m.group(1)
                            # Stop at a sentence break or a fence; the numbers belong to this citation only.
                            tail = re.split(r"[;)]|\.\s|\.$", tail)[0]
                            for n in NUM.findall(tail):
                                yield os.path.relpath(path, root), lineno, int(n)


def exceptions(root):
    """Declared gaps: a citation that cannot be resolved and says why, printed rather than passed in silence."""
    path = os.path.join(root, "scripts", "entry-citation-exceptions.txt")
    out = []
    if os.path.exists(path):
        for line in open(path, encoding="utf-8"):
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(None, 2)
            if len(parts) >= 2:
                out.append((int(parts[0]), parts[1], parts[2] if len(parts) > 2 else ""))
    return out


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    have = entry_numbers(os.path.join(root, "docs", "DECISIONS.md"))
    if not have:
        print("entry citations: docs/DECISIONS.md defines no entry, so nothing can resolve")
        return 1
    bad = []
    cited = 0
    for path, lineno, n in citations(root):
        if n > max(have) or n < 1:
            # A number past the last entry is a citation of something not written yet; a small number is prose
            # ("entry 5 of the array") and not a citation.
            if n > max(have):
                bad.append((path, lineno, n))
            continue
        cited += 1
        if n not in have:
            bad.append((path, lineno, n))
    declared = exceptions(root)
    resolved_bad = []
    for path, lineno, n in bad:
        if any(n == dn and path == dp for dn, dp, _why in declared):
            continue
        resolved_bad.append((path, lineno, n))
    bad = resolved_bad
    for path, lineno, n in bad:
        print("entry citations: %s:%d cites entry %d, which docs/DECISIONS.md does not define" % (path, lineno, n))
    if bad:
        print("entry citations: %d citation(s) resolve to nothing" % len(bad))
        return 1
    if declared:
        # A declared gap is an exemption, and an exemption nobody re-checks only grows. Each one is still needed only when
        # the file still cites that entry and that entry is still undefined: a citation removed, or an entry written that
        # fills the hole, makes the declaration a claim about a tree that no longer exists
        # (docs/DECISIONS.md entry 509).
        stale = []
        still_cited = {(path, n) for path, _lineno, n in citations(root)}
        for number, path, _why in declared:
            if number in have:
                stale.append((number, path, "docs/DECISIONS.md defines entry %d now" % number))
            elif (path, number) not in still_cited:
                stale.append((number, path, "%s no longer cites entry %d" % (path, number)))
        for number, path, why in stale:
            print("entry citations: scripts/entry-citation-exceptions.txt declares entry %d in %s, and %s - so the "
                  "exemption is not needed and is a claim about a tree that no longer exists" % (number, path, why))
        if stale:
            return 1
        print("entry citations: %d declared gap(s) in scripts/entry-citation-exceptions.txt are still needed and still "
              "unresolvable" % len(declared))
    print("entry citations: %d citations resolve to entries in docs/DECISIONS.md" % cited)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
