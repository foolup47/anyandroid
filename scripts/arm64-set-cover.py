#!/usr/bin/env python3
"""The set-cover curve: the shortest list of forms that gets a share of the corpus to agree.

usage: arm64-set-cover.py <caseforms-file>

`caseforms-file` is what `PAIR_HISTOGRAM_CASE_FORMS=1 pair_histogram --dirs ...` prints: one line per case with the words
the builder refused anywhere on that case's executed path (docs/DECISIONS.md entries 652 and 654). Each word is named by
`llvm-mc-14 --disassemble --triple=aarch64`, so the forms in the order below are a disassembler's names and not a table
written to match this script.

The greedy step picks the form that leaves the fewest cases with any refusal remaining, and the curve says how many cases
would agree after each step. Cases with no refusal already agree and are counted before the first step.
"""
import collections
import subprocess
import sys

TRIPLE = "aarch64"


def mnemonic(word):
    value = int(word, 16)
    raw = " ".join("0x%02x" % ((value >> (8 * i)) & 0xFF) for i in range(4))
    run = subprocess.run(
        ["llvm-mc-14", "--disassemble", "--triple=" + TRIPLE],
        input=raw + "\n", capture_output=True, text=True,
    )
    lines = [l.strip() for l in run.stdout.strip().split("\n") if l.strip() and not l.strip().startswith(".")]
    if not lines:
        return "?"
    return lines[-1].split()[0]


def main():
    if len(sys.argv) < 2:
        print("usage: arm64-set-cover.py <caseforms-file>", file=sys.stderr)
        return 2
    cases = []
    with open(sys.argv[1], encoding='utf-8') as handle:
        lines = handle.readlines()
    for line in lines:
        fields = line.split()
        if not fields or fields[0] != "caseforms":
            continue
        cases.append((fields[1], fields[2:]))
    if not cases:
        print("arm64 set cover: no caseforms lines, so nothing was measured", file=sys.stderr)
        return 1
    cache = {}
    named = []
    for name, words in cases:
        forms = set()
        for w in words:
            if w not in cache:
                cache[w] = mnemonic(w)
            forms.add(cache[w])
        named.append((name, forms))
    total = len(named)
    covered = set()
    chosen = []
    def remaining(covered):
        return [c for c in named if c[1] - covered]
    def agree(covered):
        return total - len(remaining(covered))
    print("arm64 set cover: %d case(s), %d already agree, %d carry at least one refusal" % (
        total, agree(covered), len(remaining(covered))))
    print("arm64 set cover: curve: 0 form(s) covered, %d case(s) agree (%.1f%%)" % (
        agree(covered), 100.0 * agree(covered) / total))
    step = 0
    while remaining(covered):
        step += 1
        best, best_remaining = None, None
        for f in sorted({f for _, forms in named for f in forms} - covered):
            after = len(remaining(covered | {f}))
            if best_remaining is None or after < best_remaining:
                best, best_remaining = f, after
        before = agree(covered)
        covered.add(best)
        chosen.append(best)
        print("arm64 set cover: step %d: %-10s %d case(s) agree (%.1f%%), %d still carry a refusal" % (
            step, best, agree(covered), 100.0 * agree(covered) / total, best_remaining))
    print("arm64 set cover: %d form(s) in the greedy order: %s" % (len(chosen), ", ".join(chosen)))
    for share in (25, 50, 75, 90, 100):
        need = None
        for k in range(0, len(chosen) + 1):
            if 100.0 * agree(set(chosen[:k])) / total >= share:
                need = k
                break
        print("arm64 set cover: %d%% of the corpus needs %s form(s)" % (share, need))
    return 0


if __name__ == "__main__":
    sys.exit(main())
