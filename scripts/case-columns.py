#!/usr/bin/env python3
"""The per-case compare directives of the b1a fixture.

A case declares the columns it writes on a `// compare:` line above its label. This script fails when a case has
no directive, applies the declaration to both result files so only the declared columns are compared, and prints
the cases whose capture it cannot follow from the instructions, which are a review item and not a pass
(docs/DECISIONS.md entry 248).

Usage: case-columns.py <cases.s> <oracle.txt> <ours.txt>
"""
import os
import re
import sys

WRITE = re.compile(r"^[a-z][a-z0-9.]*\s+([xw])(\d+),")

# A store names a register it reads, not one it writes, so `str x0, [x9]` is not a write of x0. Counting it as one let a
# directive declare the registers a case stores instead of the ones it writes, and B1a's case_ldstimm_widths passed for
# exactly that reason (docs/DECISIONS.md entry 595).
STORE = {"str", "stur", "strb", "strh", "sturb", "sturh", "stp", "stnp", "stlr", "stlrb", "stlrh"}

# A load pair writes two registers, and the first-operand pattern sees one.
PAIR_LOAD = {"ldp", "ldnp", "ldpsw"}

# These name registers they read in the first operand position, so the pattern counted them as writes: `cmp x0, x2` made
# case_dpreg_cond report x0 written but undeclared, and the honest fix is to read the instruction (entry 596).
READS_ONLY = {"cmp", "cmn", "tst", "ccmp", "ccmn"}


def macros_in(path):
    """The fixture's own macros, so a case written through one is read rather than counted as writing nothing."""
    macros = {}
    current = None
    for line in open(path, encoding="utf-8"):
        text = line.strip()
        m = re.match(r"^\.macro\s+([A-Za-z_][A-Za-z0-9_]*)", text)
        if m:
            current = m.group(1)
            macros[current] = []
            continue
        if current is not None:
            if text.startswith(".endm"):
                current = None
                continue
            macros[current].append(text)
    return macros


def expand(text, macros):
    """A macro invocation becomes its body, with the call's arguments in place of the parameters."""
    parts = text.split(None, 1)
    name = parts[0].split(".")[0]
    if name not in macros:
        return [text]
    call = [a.strip() for a in parts[1].split(",")] if len(parts) > 1 else []
    out = []
    for line in macros[name]:
        out.extend(expand(", ".join(call) if line.startswith("\\") else line, macros))
    return out


def read(path):
    decl = {}
    body = {}
    pending = None
    cur = None
    macros = macros_in(path)
    for line in open(path, encoding="utf-8"):
        text = line.strip()
        m = re.match(r"^//\s*compare:\s*(.*)$", text)
        if m:
            pending = m.group(1).split()
            continue
        m = re.match(r"^(case_[A-Za-z0-9_]+):", text)
        if m:
            cur = m.group(1)
            if pending is None:
                print("case-columns: %s has no compare directive" % cur, file=sys.stderr)
                sys.exit(1)
            # `// compare: none` is an explicit declaration that a case carries nothing out through a compared register,
            # which is different from a case that forgot its directive: the first is a claim the row can count, the second
            # is refused above (docs/DECISIONS.md entry 596).
            decl[cur] = [int(c[1:]) for c in pending if c != "none"]
            body[cur] = []
            pending = None
            continue
        if cur is None:
            continue
        # A case ends at the next case label, not at its first `ret`: a case with two return paths - case_branch_call
        # calls one label and returns into another - writes registers after the first one, and stopping there hid x0 and
        # x2 from both counters (docs/DECISIONS.md entry 596).
        if text:
            for expanded in expand(text, macros):
                if expanded:
                    body[cur].append(expanded)
    return decl, body


def mask(path, decl):
    kept = 0
    out = path + ".masked"
    with open(path, encoding="utf-8") as src, open(out, "w", encoding="utf-8", newline="\n") as dst:
        for line in src:
            parts = line.split()
            if not parts or parts[0] not in decl:
                dst.write(line)
                continue
            cols = decl[parts[0]]
            values = parts[1:9]
            rest = parts[9:]
            dst.write(parts[0] + "".join(" " + values[c] for c in cols) + "".join(" " + r for r in rest) + "\n")
            kept += 1
    os.replace(out, path)
    return kept


def main(argv):
    if len(argv) != 4:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    decl, body = read(argv[1])
    review = []
    undeclared = 0
    for name, cols in decl.items():
        seen = set()
        reads_fpsr = False
        for text in body.get(name, []):
            if text.startswith("mrs x7, fpsr") or text.startswith("mov x7,"):
                reads_fpsr = True
            mnemonic = text.split(None, 1)[0].split(".")[0]
            m = None if mnemonic in STORE or mnemonic in READS_ONLY else WRITE.match(text)
            if m:
                n = int(m.group(2))
                if n <= 7:
                    seen.add(n)
            if mnemonic in PAIR_LOAD:
                # A load pair names two registers it writes, and the first-operand pattern sees one: `ldp x2, x3, [x9]`
                # wrote x3 that nothing counted, so a case declaring it was refused for declaring a register nothing
                # writes (docs/DECISIONS.md entry 596).
                second = re.match(r"^[a-z][a-z0-9.]*\s+[xw]\d+,\s*([xw])(\d+),", text)
                if second and int(second.group(2)) <= 7:
                    seen.add(int(second.group(2)))
        if reads_fpsr and 7 not in cols:
            print(
                "case-columns: %s reads FPSR into x7 and does not declare it" % name,
                file=sys.stderr,
            )
            return 1
        undeclared += len([c for c in seen if c not in cols])
        # The missing check runs before the review branch, and the review branch is only for a case that declares nothing:
        # a case gutted until it writes nothing at all used to reach `not seen` with its declaration intact and pass, so
        # removing the only write from a small case was a green edit (docs/DECISIONS.md entry 596).
        missing = [c for c in cols if c not in seen]
        if not seen and not cols:
            review.append(name)
            continue
        if missing:
            print(
                "case-columns: %s declares columns %s that no instruction in it writes"
                % (name, missing),
                file=sys.stderr,
            )
            return 1
    kept = mask(argv[2], decl)
    mask(argv[3], decl)
    if kept == 0:
        print("case-columns: no case line carried a declared name, so nothing was compared", file=sys.stderr)
        return 1
    flags = sum(1 for c in decl.values() if 7 in c)
    # The row's own sentence is assembled here, from what the run did, so it cannot claim more than the check
    # counted (docs/DECISIONS.md entry 251).
    # The label is the caller's, not this file's: a literal here printed one rung's name in every other rung's log once the
    # line was made universal (docs/DECISIONS.md entry 593).
    label = os.environ.get("CASE_COLUMNS_LABEL", "case-columns")
    print(
        "%s: %d cases, %d declared, %d compared, %d with flags compared, %d written but undeclared"
        % (label, len(decl), len(decl), kept, flags, undeclared)
    )
    if review:
        print("%s: %d case(s) declare nothing because no instruction in them writes a compared register: %s"
              % (label, len(review), " ".join(sorted(review))))
    # The counters are the assertion, not a description of one (entry 593): a declared case that never appeared in the results,
    # or a register written that the declaration does not cover, is a failure of the row that asked for this report.
    if len(decl) != kept:
        print(
            "%s: FAILED: %d case(s) declared and %d compared, so a declared case was not compared"
            % (label, len(decl), kept),
            file=sys.stderr,
        )
        return 1
    if undeclared:
        print(
            "%s: FAILED: %d register(s) written but undeclared, so something was written that nothing checks"
            % (label, undeclared),
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
