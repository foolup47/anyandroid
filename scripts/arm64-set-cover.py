#!/usr/bin/env python3
"""The cover curve: the shortest list of families that gets a share of the corpus to agree.

usage: arm64-set-cover.py <caseforms-file>

`caseforms-file` is what `PAIR_HISTOGRAM_CASE_FORMS=1 pair_histogram --dirs ...` prints: one line per case with the words
the builder refused anywhere on that case's executed path (docs/DECISIONS.md entries 652 and 655). The grouping and the
curve are computed from the encoding class alone - bit 31 and bits 28:25, the field the architecture's own tables split the
instruction set on - so this runs on any host, with no disassembler (docs/DECISIONS.md entry 655). `llvm-mc-14` is used only
to decorate a family with mnemonic names, and when it is absent the classes are printed without names and the script says so
rather than failing.
"""
import collections
import shutil
import subprocess
import sys

TRIPLE = "aarch64"


def family(word):
    value = int(word, 16)
    return "op1=%d op0=%s" % ((value >> 31) & 1, format((value >> 25) & 0xF, "04b"))


def disassembler():
    for name in ("llvm-mc-14", "llvm-mc"):
        if shutil.which(name):
            return name
    return None


def mnemonics(words):
    tool = disassembler()
    if tool is None or not words:
        return None
    raw = []
    for w in words:
        value = int(w, 16)
        raw.append(" ".join("0x%02x" % ((value >> (8 * i)) & 0xFF) for i in range(4)))
    run = subprocess.run(
        [tool, "--disassemble", "--triple=" + TRIPLE],
        input="\n".join(raw) + "\n", capture_output=True, text=True,
    )
    names = [l.strip() for l in run.stdout.split("\n") if l.strip() and not l.strip().startswith(".")]
    if len(names) == len(words):
        return [n.split()[0] for n in names]
    # llvm-mc prints nothing for a word it cannot decode and says so on stderr with the input line number, so the names are
    # realigned by those line numbers rather than by counting: a batch that silently drops a word would otherwise shift every
    # name after it and report a different mnemonic total for the same corpus (docs/DECISIONS.md entry 656).
    skipped = set()
    for line in run.stderr.split("\n"):
        parts = line.split(":")
        if len(parts) >= 2 and parts[1].strip().isdigit() and "invalid instruction encoding" in line:
            skipped.add(int(parts[1].strip()))
    out = []
    at = 0
    for index in range(1, len(words) + 1):
        if index in skipped:
            out.append("?")
            continue
        if at >= len(names):
            return None
        out.append(names[at].split()[0])
        at += 1
    return out


def main():
    if len(sys.argv) < 2:
        print("usage: arm64-set-cover.py <caseforms-file>", file=sys.stderr)
        return 2
    cases = []
    with open(sys.argv[1], encoding="utf-8") as handle:
        for line in handle:
            fields = line.split()
            if fields and fields[0] == "caseforms":
                cases.append((fields[1], fields[2:]))
    if not cases:
        print("arm64 set cover: no caseforms lines, so nothing was measured", file=sys.stderr)
        return 1
    total_cases = len(cases)
    already = sum(1 for _, words in cases if not words)
    print("arm64 set cover: %d case(s), %d already agree, %d carry at least one refusal" % (
        total_cases, already, total_cases - already))

    def greedy(keysets, total_cases):
        """The greedy cover, in time linear in the corpus: each case carries how many of its keys are still uncovered, so
        a key's gain is the number of cases it would finish, and covering a key only touches the cases that name it."""
        uncovered = [len(fs) for fs in keysets]
        holders = collections.defaultdict(list)
        for i, fs in enumerate(keysets):
            for k in fs:
                holders[k].append(i)
        remaining = sum(1 for n in uncovered if n)
        order = []
        while remaining:
            best, best_gain = None, -1
            for k, cases_here in holders.items():
                gain = sum(1 for i in cases_here if uncovered[i] == 1)
                if gain > best_gain or (gain == best_gain and best is not None and k < best):
                    best, best_gain = k, gain
            order.append(best)
            for i in holders.pop(best):
                if uncovered[i]:
                    uncovered[i] -= 1
                    if uncovered[i] == 0:
                        remaining -= 1
            if best_gain <= 0 and not remaining:
                break
        return order

    def curve(keysets, order, total_cases, label):
        chosen = set()
        reached = {}
        for k, key in enumerate(order, start=1):
            chosen.add(key)
            got = sum(1 for fs in keysets if fs <= chosen)
            reached[k] = got
            if k in (1, len(order)):
                continue
        for share in (25, 50, 75, 95, 100):
            need = None
            for k in range(0, len(order) + 1):
                got = sum(1 for fs in keysets if fs <= set(order[:k]))
                if 100.0 * got / total_cases >= share:
                    need = k
                    break
            print("arm64 set cover: %s: %d%% of the corpus needs %s key(s)" % (label, share, need))
        print("arm64 set cover: %s: %d distinct key(s) in the greedy order" % (label, len(order)))

    word_forms = [set(words) for _, words in cases]
    form_order = greedy(word_forms, len(word_forms))
    curve(word_forms, form_order, len(word_forms), "forms")
    fam_forms = [{family(w) for w in words} for _, words in cases]
    fam_order = greedy(fam_forms, len(fam_forms))
    curve(fam_forms, fam_order, len(fam_forms), "families")
    named = [(name, {family(w) for w in words}) for name, words in cases]

    # The names are decoration: the curve above never needed them.
    words_by_family = collections.defaultdict(set)
    for _, words in cases:
        for w in words:
            words_by_family[family(w)].add(w)
    tool = disassembler()
    if tool is None:
        print("arm64 set cover: no disassembler on this host, so the families are named by their encoding class only")
        for f in fam_order:
            print("arm64 set cover: family %-16s %d encoding(s), names unavailable" % (f, len(words_by_family[f])))
        return 0
    for f in fam_order:
        names = mnemonics(sorted(words_by_family[f]))
        if names is None:
            print("arm64 set cover: family %-16s %d encoding(s), names unavailable" % (f, len(words_by_family[f])))
            continue
        print("arm64 set cover: family %-16s %d encoding(s), %d mnemonic(s): %s" % (
            f, len(words_by_family[f]), len(set(names)), ", ".join(sorted(set(names)))))
    return 0


if __name__ == "__main__":
    sys.exit(main())
