#!/usr/bin/env python3
"""The unnamed refusals are a set of words, and this compares the set the row measured with the one the entry declares.

Why a count was not enough. `scripts/arm64-refusal-unnamed.txt` held one number - 117 - and the pair row compared the
measured count against it (docs/DECISIONS.md entry 880). A count cannot name its members: swap one refused case for
another and the ratchet stays green while the list of what the translator does not cover has changed completely. So the
declared file carries one line per unnamed refusal, `fixture<TAB>case<TAB>offset<TAB>word`, and the row reds when the
measured set and the declared set differ in either direction, naming each line that joined and each line that left
(docs/DECISIONS.md entry 916).

It also prints the unnamed refusals by family, from the table entry 892 committed. That table is what the census reads to
say which family is worth writing next, and printing the unnamed subset by family is what makes the next cut an order
rather than a choice: a reader sees the largest family the count is made of, in the row's own output.

usage: arm64-refusal-unnamed-check.py --measured FILE --declared FILE

What it does not establish: that a declared line is still refused for the reason it was refused for. The word is the
refusal the pair reported, and a form that starts being translated and another that starts being refused for it would move
two lines and be seen; a form that changes its refusal offset alone would not.
"""
import sys
from pathlib import Path

FAMILIES = Path("scripts/arm64-refusal-families.txt")


def lines(path):
    """The data lines of a file: comments and blanks are the file's own prose, not its set."""
    out = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        out.append(line)
    return out


def families():
    table = {}
    for line in FAMILIES.read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        fixture, case, family = line.split("\t")
        table[(fixture, case)] = family
    return table


def main(argv):
    measured_path = declared_path = None
    args = list(argv[1:])
    while args:
        arg = args.pop(0)
        if arg == "--measured" and args:
            measured_path = args.pop(0)
        elif arg == "--declared" and args:
            declared_path = args.pop(0)
        else:
            sys.stderr.write("unnamed refusals: %s is not an argument this check takes\n" % arg)
            return 2
    if not measured_path or not declared_path:
        sys.stderr.write("unnamed refusals: --measured and --declared are both required\n")
        return 2

    measured = set(lines(measured_path))
    declared = set(lines(declared_path))
    joined = sorted(measured - declared)
    left = sorted(declared - measured)
    print(
        "unnamed refusals: %d measured, %d declared, %d joined the count with no line, %d declared and not measured"
        % (len(measured), len(declared), len(joined), len(left))
    )
    problems = 0
    for line in joined:
        print("unnamed refusals: FAILED: %s joined the count and %s does not carry it" % (line, "scripts/arm64-refusal-unnamed.txt"))
        problems += 1
    for line in left:
        print(
            "unnamed refusals: FAILED: %s is declared in scripts/arm64-refusal-unnamed.txt and was not measured, so the "
            "list is behind the tree" % line
        )
        problems += 1

    # The family each measured refusal belongs to, printed largest first. A measured line whose case is not in the table is
    # a refusal nothing has classified, which is the state entry 892's census reds on and this check refuses for the same
    # reason: the order the next cut is chosen from would then have a hole in it and would not say so.
    table = families()
    by_family = {}
    for line in sorted(measured):
        parts = line.split("\t")
        family = table.get((parts[0], parts[1]), None) if len(parts) >= 2 else None
        if family is None:
            print("unnamed refusals: FAILED: %s has no family in scripts/arm64-refusal-families.txt" % line)
            problems += 1
            continue
        by_family[family] = by_family.get(family, 0) + 1
    for family, count in sorted(by_family.items(), key=lambda kv: (-kv[1], kv[0])):
        print('unnamed refusals: family "%s": %d' % (family, count))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
