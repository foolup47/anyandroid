#!/usr/bin/env python3
"""Derive the `// compare:` directive of every case in an ARM64 fixture from the instructions it contains.

The directive is the only per-case statement of what a case is meant to write (docs/DECISIONS.md entry 594). Without one,
nothing asserts intent: an edit that removes the instruction writing a compared register shrinks that case's row on both
sides, the counts still match, the two implementations still agree, and the row stays green. With one, `case-columns.py`
fires "declares columns that no instruction in it writes".

The derivation can only ever describe what is there, never what should be, so it is a starting point for a reviewed diff
and not an oracle: what it derives is exactly the registers the instructions write, and a case whose intent differs from its
instructions has a fixture problem that no tool can see.

Scope: the general registers the harness compares, x0 to x7, in the numbering the directives already use. The flags are
always compared and are not declared, and the floating-point and vector files are outside this numbering entirely.

Usage: arm64-case-directives.py <cases.s> [--write]
  without --write it prints, per case, the directive it would insert and exits non-zero if any case cannot be derived;
  with --write it inserts the directives into the file, leaving every other line untouched.
"""
import re
import sys

DEST_FIRST = {
    "mov", "movz", "movk", "movn", "adr", "adrp", "ldr", "ldrb", "ldrh", "ldrsw", "ldur",
    "add", "adds", "sub", "subs", "and", "ands", "orr", "eor", "bic", "orn", "eon", "bics",
    "lsl", "lsr", "asr", "ror", "mul", "madd", "msub", "smulh", "umulh", "udiv", "sdiv",
    "neg", "negs", "mvn", "ubfx", "sbfx", "ubfiz", "sbfiz", "bfi", "bfxil", "bfc", "extr", "clz", "rbit", "rev",
    "rev16", "rev32", "umov", "smov", "csel", "csinc", "csinv", "csneg", "cset", "csetm",
    "fcvtzs", "fcvtzu", "scvtf", "ucvtf", "fmov", "abs",
}
NO_DEST = {
    "ret", "str", "strb", "strh", "stur", "stp", "ldp", "msr", "svc", "bl", "blr", "br",
    "cmp", "cmn", "ccmp", "ccmn", "tst", "nop", "b", "brk", "dmb", "dsb", "isb", "yield", "hint",
    "stlr", "stlrb", "stlrh", "stnp", "sturb", "sturh",
    "stlr", "stlrb", "stlrh", "stnp", "sturb", "sturh",
}
REG = re.compile(r"^([xw])(\d+)$")


def derive(lines, macros=None, call=None):
    """The compared registers a case's instruction lines write, as the directive's tokens."""
    written = set()
    unknown = []
    macros = macros or {}
    for text in lines:
        if text.startswith("\\") and call:
            text = ", ".join(call)
        if text.startswith(".") or text.startswith("//"):
            continue
        if re.match(r"^([A-Za-z_][A-Za-z0-9_]*|[0-9]+):", text) or text[:1] in ("\t", "#"):
            continue
        parts = text.split(None, 1)
        mnemonic = parts[0].split(".")[0]
        operands = []
        if len(parts) > 1:
            operands = [o.strip() for o in parts[1].split(",")]
        if mnemonic in ("ldp",):
            targets = operands[:2]
        elif mnemonic in NO_DEST:
            continue
        elif mnemonic in DEST_FIRST:
            targets = operands[:1]
        elif mnemonic.startswith("b") and mnemonic not in ("bic", "bics"):
            continue
        elif mnemonic in macros:
            # A macro this fixture defines is read by its own body, so PAIR in the b5 slices declares the x0 and x1 its
            # ldr lines write rather than being refused or guessed from its name (entry 594). A body line that starts
            # with a parameter is the call's own instruction, so the call's arguments are substituted and read.
            inner, inner_unknown = derive(macros[mnemonic], macros, call=operands)
            written |= inner
            unknown.extend(inner_unknown)
            continue
        else:
            # A mnemonic this table does not know is read by its first operand: a general register there is a write the
            # declaration must cover, a vector or floating-point register is outside the compared set, and anything else is
            # refused rather than guessed (entry 594).
            first = operands[0] if operands else ""
            if REG.match(first):
                targets = [first]
            elif re.match(r"^[vsdqhb]\d", first):
                continue
            else:
                unknown.append(mnemonic)
                continue
        for target in targets:
            m = REG.match(target)
            if m and int(m.group(2)) <= 7:
                written.add(int(m.group(2)))
    return written, unknown


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    path = argv[1]
    write = "--write" in argv[2:]
    lines = open(path, encoding="utf-8").read().split("\n")

    # Split the file into the preamble and one segment per case, so a directive can be written above its label and every
    # other line stays where it was.
    preamble = []
    cases = []          # (label line, body lines)
    for line in lines:
        if re.match(r"^case_[A-Za-z0-9_]+:", line.strip()):
            cases.append([line, []])
            continue
        if cases:
            cases[-1][1].append(line)
        else:
            preamble.append(line)

    # Macro bodies, so a case written through one of the fixture's own macros is read rather than refused.
    macros = {}
    in_macro = None
    for line in lines:
        text = line.strip()
        m = re.match(r"^\.macro\s+([A-Za-z_][A-Za-z0-9_]*)", text)
        if m:
            in_macro = m.group(1)
            macros[in_macro] = []
            continue
        if in_macro is not None:
            if text.startswith(".endm"):
                in_macro = None
                continue
            macros[in_macro].append(text)

    # A case that already carries a directive is not overwritten silently: --write used to insert a second one above the
    # label, leaving the file with two claims about the same case and the checker reading whichever came first. The
    # refusal names the cases, and --replace is the explicit way to say the old declarations are what is being replaced
    # (docs/DECISIONS.md entry 598).
    replace = "--replace" in argv[2:]
    already = []
    for index, line in enumerate(lines):
        if re.match(r"^case_[A-Za-z0-9_]+:", line.strip()):
            for back in (1, 2):
                if index - back >= 0 and re.match(r"^// compare:", lines[index - back].strip()):
                    already.append(line.strip().rstrip(":"))
                    break
    if write and already and not replace:
        print(
            "arm64 directives: %d case(s) already carry a directive and --write would add a second one: %s"
            % (len(already), " ".join(already)),
            file=sys.stderr,
        )
        print("arm64 directives: nothing was written; pass --replace to replace the existing declarations", file=sys.stderr)
        return 1

    derived = 0
    failures = []
    out = list(preamble)
    for label, body in cases:
        name = label.strip().rstrip(":")
        instructions = []
        for line in body:
            text = line.strip()
            if not text or text.startswith("//") or text.startswith(".") or re.match(r"^[A-Za-z_][A-Za-z0-9_]*:", text):
                continue
            instructions.append(text)
        written, unknown = derive(instructions, macros)
        if unknown:
            failures.append("%s: instructions this tool does not read, so it cannot say what it writes: %s"
                            % (name, " ".join(sorted(set(unknown)))))
        if not written:
            # An explicit `none` rather than a refusal: the case is real, it simply carries nothing out through a compared
            # register, and the checker counts those separately from a case that forgot its directive (entry 596).
            if replace and out and re.match(r"^// compare:", out[-1].strip()):
                out.pop()
            out.append("// compare: none")
            out.append(label)
            out.extend(body)
            derived += 1
            continue
        if replace and out and re.match(r"^// compare:", out[-1].strip()):
            out.pop()
        out.append("// compare: %s" % " ".join("x%d" % n for n in sorted(written)))
        out.append(label)
        out.extend(body)
        derived += 1

    if failures:
        for f in failures:
            print("arm64 directives: %s" % f, file=sys.stderr)
        print("arm64 directives: %d case(s) derived, %d refused" % (derived, len(failures)), file=sys.stderr)
        return 1
    if write:
        open(path, "w", encoding="utf-8", newline="\n").write("\n".join(out))
        print("arm64 directives: %d case(s) derived from their instructions and written into %s" % (derived, path), file=sys.stderr)
    else:
        print("\n".join(out))
        print("arm64 directives: %d case(s) derived from their instructions; not written (no --write)" % derived, file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
