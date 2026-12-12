#!/usr/bin/env python3
"""Every public unsafe function documents its safety contract, or is on the checked-in baseline.

A ratchet rather than a wall: `scripts/unsafe-safety-baseline.txt` lists the functions that lacked a contract when the
row was introduced, and this fails when the population grows - a new function without a contract, or a new file joining
the baseline - and also when a baseline entry has been resolved and not removed, so the number only moves one way
(docs/DECISIONS.md entry 298).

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


BASELINE = os.path.join("scripts", "unsafe-safety-baseline.txt")


def load_baseline(root):
    path = os.path.join(root, BASELINE)
    if not os.path.exists(path):
        return set()
    out = set()
    for line in open(path):
        line = line.strip()
        if line and not line.startswith("#"):
            out.add(line)
    return out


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
    baseline = load_baseline(root)
    now = {"%s\t%s" % (path, fn) for path, _lineno, fn, _why in findings}
    new = [f for f in findings if "%s\t%s" % (f[0], f[2]) not in baseline]
    resolved = sorted(baseline - now)
    for path, lineno, fn, why in new:
        print("unsafe safety docs: %s:%d pub unsafe fn %s has %s, and is not on the baseline"
              % (path, lineno, fn, why))
    for entry in resolved:
        print("unsafe safety docs: %s has a contract now and is still on the baseline; remove it in this commit"
              % entry.replace("\t", " "))
    if new or resolved:
        print("unsafe safety docs: %d new finding(s), %d resolved baseline entr(ies), baseline %d, tree %d"
              % (len(new), len(resolved), len(baseline), len(now)))
        return 1
    print("unsafe safety docs: %d Rust files, %d public unsafe function(s) without a contract, all on the baseline "
          "of %d - no new one" % (total, len(now), len(baseline)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
