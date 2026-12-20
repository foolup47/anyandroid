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
    with open(path, errors="replace", encoding="utf-8") as fh:
        text = fh.read()
    if "allow(clippy::missing_safety_doc)" not in text:
        return 0
    return len([1 for line in text.splitlines() if FN.match(line)])


def scan(path):
    with open(path, errors="replace", encoding="utf-8") as fh:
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


def norm(path):
    """One spelling for a path, on both sides of the comparison.

    `os.path.relpath` returns `crates\\shim\\src\\stdio.rs` on Windows and the baseline holds
    `crates/shim/src/stdio.rs`, so without this the two sides name the same 72 functions and compare as 72 new
    findings plus 72 resolved entries - which is what the first Windows run of this row reported (docs/DECISIONS.md
    entry 326). The walk and the baseline both go through here, so a baseline written on either host compares.
    """
    return path.replace("\\", "/")


def load_baseline(root, path=None, normalise=True):
    path = path or os.path.join(root, BASELINE)
    if not os.path.exists(path):
        return set(), 0
    out = set()
    rewritten = 0
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        entry = norm(line) if normalise else line
        if entry != line:
            rewritten += 1
        out.add(entry)
    return out, rewritten


def main(argv):
    root = argv[1] if len(argv) > 1 and not argv[1].startswith("--") else "."
    baseline_path = None
    if "--baseline" in argv:
        baseline_path = argv[argv.index("--baseline") + 1]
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
                          % (norm(os.path.relpath(os.path.join(dirpath, name), root)), n))
    baseline, rewritten = load_baseline(root, baseline_path)
    if rewritten:
        print("unsafe safety docs: %d baseline entr(ies) were written with a different path separator and were "
              "normalised before comparing" % rewritten)
    now = {"%s\t%s" % (norm(path), fn) for path, _lineno, fn, _why in findings}
    new = [f for f in findings if "%s\t%s" % (norm(f[0]), f[2]) not in baseline]
    resolved = sorted(baseline - now)
    # A ratchet whose message cannot tell "the tree grew" from "the two sides spell a path differently" costs a run
    # every time it happens, and the first Windows run of this row is what that cost (docs/DECISIONS.md entry 326).
    # When a new finding and a resolved entry share a file name and a function name, they are probably one entry the
    # two sides spell differently, and the row says so before the reader reads it as a finding.
    if new and resolved:
        shared = sorted({(os.path.basename(f[0]), f[2]) for f in new}
                        & {(os.path.basename(entry.split("\t", 1)[0]), entry.split("\t", 1)[1]) for entry in resolved})
        if shared:
            print("unsafe safety docs: %d of the new findings and the resolved entries share a file name and a function "
                  "name, so the two sides may be spelling the same path differently rather than describing a change in "
                  "the tree. First shared: %s in %s" % (len(shared), shared[0][1], shared[0][0]))
    for path, lineno, fn, why in new:
        print("unsafe safety docs: %s:%d pub unsafe fn %s has %s, and is not on the baseline"
              % (norm(path), lineno, fn, why))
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
