#!/usr/bin/env python3
"""Every public unsafe function documents its safety contract.

    scripts/unsafe-safety-docs.py [tree root]

Why a row of its own: clippy's `missing_safety_doc` only fires on code it compiles, so a file behind
`cfg(windows)` was never linted on the Linux gate, and the first Windows clippy run found two in
`crates/native/src/shim/winclock.rs` (docs/DECISIONS.md entry 297). This reads every `.rs` file in the tree whatever
the platform, so a Windows-only unsafe function is checked on the machine that runs the gate.

A function passes when the contiguous `///` block directly above it contains a `# Safety` heading. A function with no
doc comment at all fails too: the lint asks for a contract, not for a heading.
"""
import os
import re
import sys

SKIP_DIRS = {".git", "target", "__pycache__", "node_modules"}
FN = re.compile(r"^\s*pub (?:const )?unsafe (?:extern \"[^\"]*\" )?fn (\w+)")


def hidden_by_allow(path):
    """Functions a file's own `allow(clippy::missing_safety_doc)` keeps out of the lint, counted so the debt is visible."""
    with open(path, errors="replace") as fh:
        text = fh.read()
    if "allow(clippy::missing_safety_doc)" not in text:
        return 0
    return len([1 for line in text.splitlines() if FN.match(line)])


def scan(path):
    with open(path, errors="replace") as fh:
        lines = fh.readlines()
    bad = []
    for i, line in enumerate(lines):
        m = FN.match(line)
        if not m:
            continue
        j = i - 1
        doc = []
        # Attributes sit between the doc block and the function (`#[cfg(unix)]` and friends), so they are skipped
        # rather than read as the end of the block: a contract written above a cfg attribute is still the contract.
        while j >= 0 and (lines[j].lstrip().startswith("///") or lines[j].lstrip().startswith("#[")):
            if lines[j].lstrip().startswith("///"):
                doc.append(lines[j])
            j -= 1
        if not any("# Safety" in d for d in doc):
            bad.append((i + 1, m.group(1), "no doc comment" if not doc else "no `# Safety` section"))
    return bad


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    total = 0
    findings = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
        for name in sorted(filenames):
            if not name.endswith(".rs"):
                continue
            path = os.path.join(dirpath, name)
            for lineno, fn, why in scan(path):
                findings.append((os.path.relpath(path, root), lineno, fn, why))
            total += 1
    hidden = 0
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
        for name in sorted(filenames):
            if name.endswith(".rs"):
                n = hidden_by_allow(os.path.join(dirpath, name))
                if n:
                    hidden += n
                    print("unsafe safety docs: %s keeps %d public unsafe function(s) out of this check with an allow"
                          % (os.path.relpath(os.path.join(dirpath, name), root), n))
    for path, lineno, fn, why in findings:
        print("unsafe safety docs: %s:%d pub unsafe fn %s has %s" % (path, lineno, fn, why))
    if findings:
        print("unsafe safety docs: %d of %d files carry a public unsafe function without a contract"
              % (len(findings), total))
        return 1
    print("unsafe safety docs: %d Rust files, every public unsafe function documents `# Safety`" % total)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
