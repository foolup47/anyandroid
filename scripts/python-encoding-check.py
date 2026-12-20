#!/usr/bin/env python3
"""Every open() of a text file names its encoding.

Why (docs/DECISIONS.md entry 648): a `open(path).read()` with no encoding decodes with the host's default, which is cp1252
on the Windows runners and UTF-8 here. That is the third instance of this class in three files tonight - the text-mode
class fixed in 641, then row-entry-history, then entry-structure.py:147, whose UnicodeDecodeError is why the structure
row's mutation copies crashed on Windows instead of being refused. A class is closed by a lint, not by another instance.

A binary open ("rb", "wb", "ab") takes bytes and needs no encoding, and each one that is allowed is named in
scripts/python-encoding-allowed.txt with the reason, so the allowlist is a record rather than a rule.

usage: python-encoding-check.py [<root> ...]
"""
import io
import os
import re
import sys

OPEN = re.compile(r"\bopen\(")
BINARY = re.compile(r"[\"'](rb|wb|ab|r\+b|w\+b|rb\+)[\"']")
ALLOWED = "scripts/python-encoding-allowed.txt"


def allowed_entries(path):
    entries = set()
    if not os.path.exists(path):
        return entries
    for line in io.open(path, encoding="utf-8").read().splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        entries.add(line.split(":", 1)[0] if ":" in line else line)
    return entries


def opens_without_encoding(path):
    """(line, text) for each real `open(...)` call in that file whose arguments name no encoding and no binary mode.

    A token scan, not a line pattern: the first version matched the word inside docstrings and string literals and
    reported the checker itself three times, which is a lint that cries wolf (docs/DECISIONS.md entry 648).
    """
    import tokenize
    text = io.open(path, encoding="utf-8", errors="replace").read()
    lines = text.splitlines()
    found = []
    toks = list(tokenize.generate_tokens(io.StringIO(text).readline))
    for i, tok in enumerate(toks):
        if tok.type != tokenize.NAME or tok.string != "open":
            continue
        nxt = next((t for t in toks[i + 1:] if t.type not in (tokenize.NL, tokenize.NEWLINE, tokenize.COMMENT)), None)
        if nxt is None or nxt.string != "(":
            continue
        depth = 0
        args = []
        for t in toks[i + 1:]:
            if t.string == "(":
                depth += 1
                continue
            if t.string == ")":
                depth -= 1
                if depth == 0:
                    break
                continue
            args.append(t)
        joined = " ".join(t.string for t in args)
        if "encoding" in joined:
            continue
        if re.search(r"rb|wb|ab|r\+b|w\+b|rb\+", joined):
            continue
        line = tok.start[0]
        found.append((line, lines[line - 1].strip()[:100] if line - 1 < len(lines) else ""))
    return found


def main(argv) -> int:
    roots = argv[1:] or ["scripts", "crates", ".github"]
    allowed = allowed_entries(ALLOWED)
    offenders = []
    scanned = 0
    for root in roots:
        for dirpath, dirs, files in os.walk(root):
            if "target" in dirpath.split(os.sep) or ".git" in dirpath.split(os.sep):
                continue
            for name in sorted(files):
                if not name.endswith(".py"):
                    continue
                path = os.path.join(dirpath, name)
                if path in allowed:
                    continue
                scanned += 1
                try:
                    for number, line in opens_without_encoding(path):
                        offenders.append((path, number, line))
                except (tokenize_error := Exception):
                    offenders.append((path, 0, "could not be parsed: %s" % tokenize_error))
    for path, number, line in offenders:
        print("python encoding: %s:%d opens a text file without an encoding: %s" % (path, number, line))
    print(
        "python encoding: %d file(s) scanned under %s, %d open() call(s) without an encoding, %d allowed file(s) named"
        % (scanned, ", ".join(roots), len(offenders), len(allowed))
    )
    if offenders:
        print("python encoding: %d offender(s), and each one decodes with whatever the host defaults to" % len(offenders))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
