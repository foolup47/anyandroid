#!/usr/bin/env python3
"""What the tree refuses, per fixture, family and mnemonic.

    python3 scripts/arm64-refusal-census.py

The estimate that decides which family to write next rests on this count, and until this script existed the count was an
ad-hoc CSV that nothing could reproduce: a number that decided a plan and could not be re-derived (docs/DECISIONS.md entry
892). So the census runs the pair row, reads the refused cases it names, reads each fixture's source for the mnemonics those
cases use, and prints the refusals grouped by fixture, by family and by mnemonic.

Two properties are the point of it. It prints the pair row's own total beside its own sum and exits non-zero when the two
disagree, which is the check that would have caught the census drifting eleven refusals behind the tree. And it groups by
mnemonic as well as family, because whether a fixture's eight refusals are two forms repeated or eight different ones is the
question the plan asks, and a family name cannot answer it.
"""
import re
import subprocess
import sys
from pathlib import Path

# The family each refused case belongs to comes from the committed table, not from the mnemonics in the case's block: a
# block holds the loads, the adr and the ret that set the case up beside the form the case is about, so a family inferred
# from a block's words would be the family of the setup as often as of the refusal (docs/DECISIONS.md entry 892).
def families():
    table = {}
    for line in Path("scripts/arm64-refusal-families.txt").read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        fixture, case, family = line.split("\t")
        table[(fixture, case)] = family
    return table


CASE = re.compile(r"^case_([A-Za-z0-9_]+):\s*$")
INSN = re.compile(r"^\s+([a-z][a-z0-9]*)\b")


def mnemonics(case, source):
    """The instruction mnemonics inside one case block, macros expanded as the fixture's own .include does not matter here:
    a macro's first word is the macro, so the block is read for the words the assembler will see and the fixture's macros
    are skipped by name."""
    out, inside = [], False
    for line in source.splitlines():
        m = CASE.match(line)
        if m:
            inside = m.group(1) == case or m.group(1) == case.removeprefix("case_")
            continue
        if inside:
            s = INSN.match(line)
            if s and s.group(1) not in ("macro", "endm"):
                out.append(s.group(1))
    return out


def main():
    table = families()
    # The shell comes from the shared resolver rather than from PATH: a bare "bash" spawn on the Windows runner starts the
    # WSL launcher, which runs nothing, so the census would print zero refusals and agree with itself
    # (docs/DECISIONS.md entries 812 and 892).
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from bash_interp import bash_interpreter

    out = subprocess.run(
        [bash_interpreter("the refusal census"), "scripts/row-arm64-pair.sh"], capture_output=True, text=True
    ).stdout
    refused = {}
    for line in out.splitlines():
        m = re.search(r"arm64 pair: (\S+) refused a form in: (.*)$", line)
        if m:
            refused[m.group(1)] = m.group(2).split()
    total = re.search(r"(\d+) case\(s\) enumerated.*?(\d+) refused a form", out)
    if not total:
        print("census: FAILED: the pair row printed no total line, so this census has nothing to check itself against")
        return 1
    theirs = int(total.group(2))
    mine = sum(len(v) for v in refused.values())
    by_family, by_mnemonic = {}, {}
    for fixture in sorted(refused):
        src = Path("fixtures/arm64/%s/cases.s" % fixture).read_text(encoding="utf-8")
        print("census: %s refuses %d case(s)" % (fixture, len(refused[fixture])))
        for case in refused[fixture]:
            family = table.get((fixture, case), "unclassified")
            names = mnemonics(case.removeprefix("case_"), src)
            by_family[family] = by_family.get(family, 0) + 1
            for n in sorted(set(names)):
                by_mnemonic[n] = by_mnemonic.get(n, 0) + 1
            print("census:   %s: %s [%s]" % (case, " ".join(names) or "<no mnemonic read>", family))
    for f, c in sorted(by_family.items(), key=lambda kv: (-kv[1], kv[0])):
        print("census: family %s: %d case(s)" % (f, c))
    for n, c in sorted(by_mnemonic.items(), key=lambda kv: (-kv[1], kv[0])):
        print("census: mnemonic %s: %d case(s)" % (n, c))
    print("census: %d refused case(s) over %d fixture(s); the pair row's own total is %d" % (mine, len(refused), theirs))
    if mine != theirs:
        print("census: FAILED: this census counts %d and the pair row counts %d, so the classification and the tree have "
              "drifted apart" % (mine, theirs))
        return 1
    print("census: ok: the census and the pair row count the same refusals")
    return 0


if __name__ == "__main__":
    sys.exit(main())
