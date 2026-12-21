"""Per-case stopping point for the pair, against a committed baseline (docs/DECISIONS.md entry 666).

A case stops at its first refused form, so the agreed count barely moves while arms land; where each case stops is the
progress signal. The baseline is committed and this row fails when a case's stop moves EARLIER, because a case that used to
get further and now stops sooner is a regression even when the number of stops is unchanged.
"""
import os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASELINE = os.path.join(ROOT, "scripts", "arm64-stops-baseline.txt")
PAIR = os.path.join(ROOT, "target", "debug", "examples", "pair")
# Any refusal kind, not only Unsupported: two b1a cases (case_simd_tbl2, case_simd_tbl3) stop with PastEnd, and a parser
# that only understood Unsupported dropped them from the row entirely - 243 lines against 245 refusals, with nothing in the
# output saying a case was missing (docs/DECISIONS.md entry 668).
# Any refusal kind, and any body: `Unsupported` and `PastEnd` carry pc and word, `StackPointer` carries pc, word, form and
# field, and a regex that assumed one shape silently mis-paired the rest - six sp-sweep cases read as `now differs` when
# they were refusing on a StackPointer word (docs/DECISIONS.md entry 672).
REFUSED = re.compile(r"pair: refused at 0x[0-9a-f]+: (\w+)(?: \{ (.*) \})?")
PC_WORD = re.compile(r"pc: (\d+)(?:, word: (\d+))?")
ENUMERATED = re.compile(
    r"pair: (\d+) case\(s\) enumerated .*?, (\d+) agreed, (\d+) refused a form, (\d+) both faulted, (\d+) differed"
)
CASE_REFUSED = re.compile(r"pair (case_\S+): refused a form")
CASE_DIFFERED = re.compile(r"pair (case_\S+): DIFFERED")


def parse(text: str, rung: str) -> tuple:
    """The cases a pair run names, each with the refusal that stopped it.

    A refusal line and the case line it belongs to are matched by pending state, so a line shape this parser does not
    recognise used to leave the previous case's refusal pending and the next case was recorded with it - a StackPointer
    refusal was printed as "now differs" on the case after it (docs/DECISIONS.md entry 672). The self-check feeds one line
    of each kind, interleaved, and requires each to land on its own case.
    """
    rows = []
    expected = 0
    pending = None
    for line in text.splitlines():
        m = REFUSED.search(line)
        if m:
            body = PC_WORD.search(m.group(2) or "")
            pending = (
                (body.group(1) if body else "-"),
                (body.group(2) or "-") if body else "-",
                m.group(1),
            )
            continue
        m = CASE_REFUSED.search(line)
        if m and pending:
            rows.append((m.group(1), rung, pending[0], pending[1], pending[2]))
            pending = None
            continue
        m = CASE_DIFFERED.search(line)
        if m:
            rows.append((m.group(1), rung, "-", "-", "-"))
            pending = None
            continue
        m = ENUMERATED.search(line)
        if m:
            # refused + differed: a case that faults in both engines has a stop of its own and is not a refusal this
            # row can attribute to a form, so it is neither expected here nor counted (docs/DECISIONS.md entry 679).
            expected += int(m.group(3)) + int(m.group(5))
    return rows, expected


SELF_CHECK = """pair: refused at 0x10: Unsupported { pc: 16, word: 99 }
pair case_a: refused a form, so there is nothing to compare
pair: refused at 0x20: StackPointer { pc: 32, word: 77, form: "subs_reg", field: "Rm" }
pair case_b: refused a form, so there is nothing to compare
pair: refused at 0x30: PastEnd { pc: 48 }
pair case_c: refused a form, so there is nothing to compare
pair: 3 case(s) enumerated from x (the symbols table's case_* names), 0 agreed, 3 refused a form, 0 both faulted, 0 differed
"""


def self_check() -> int:
    rows, expected = parse(SELF_CHECK, "probe")
    want = [
        ("case_a", "probe", "16", "99", "Unsupported"),
        ("case_b", "probe", "32", "77", "StackPointer"),
        ("case_c", "probe", "48", "-", "PastEnd"),
    ]
    if rows != want:
        print("arm64 stops: self-check FAILED: the three refusal kinds did not land on their own cases", file=sys.stderr)
        for got in rows:
            print("arm64 stops:   got %s" % (got,), file=sys.stderr)
        return 1
    if expected != 3:
        print("arm64 stops: self-check FAILED: the enumerated count read %d, not 3" % expected, file=sys.stderr)
        return 1
    print("arm64 stops: self-check: Unsupported, StackPointer and PastEnd each landed on its own case with its own pc and word")
    return 0


def run() -> tuple:
    rows = []
    expected = 0
    fixtures = sorted(
        os.path.join(ROOT, "fixtures", "arm64", d, "prebuilt")
        for d in os.listdir(os.path.join(ROOT, "fixtures", "arm64"))
        if os.path.isdir(os.path.join(ROOT, "fixtures", "arm64", d, "prebuilt"))
    )
    for d in fixtures:
        blob, syms = os.path.join(d, "cases.text"), os.path.join(d, "cases.syms")
        if not (os.path.exists(blob) and os.path.exists(syms)):
            continue
        rung = os.path.basename(os.path.dirname(d))
        env = dict(os.environ, PAIR_DEBUG="1")
        out = subprocess.run(
            [PAIR, blob, "0x0", syms], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env, cwd=ROOT
        )
        text = out.stdout
        rows_here, expected_here = parse(text, rung)
        rows += rows_here
        expected += expected_here
    return sorted(rows), expected


def main() -> int:
    if "--self-check" in sys.argv:
        return self_check()
    now, expected = run()
    lines = [" ".join(r) for r in now]
    # The denominator is the corpus's own count, from the pair's enumerated line, not this row's length: a case that the
    # parser fails to pair can no longer disappear without the row saying so (docs/DECISIONS.md entry 668).
    if len(lines) != expected:
        print(
            f"arm64 stops: FAILED: {len(lines)} case(s) measured but the pair enumerated {expected} refusal(s) and differ(s);"
            " a case is missing from this row"
        )
        return 1
    # A cut that translates a form the corpus used to stop at moves those lines later, and the baseline has to move with
    # it or the row would red on every later cut. The rewrite is asked for explicitly and prints the count it wrote, so
    # the numbers before the rewrite stay in the cut's record (docs/DECISIONS.md entry 675).
    if "--write" in sys.argv:
        with open(BASELINE, "w", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")
        print(f"arm64 stops: wrote the baseline with {len(lines)} case(s) from this run")
        return 0
    if not os.path.exists(BASELINE):
        with open(BASELINE, "w", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")
        print(f"arm64 stops: no baseline existed, so this run wrote one with {len(lines)} case(s); commit it")
        return 0
    base = {}
    for line in open(BASELINE, encoding="utf-8"):
        if line.strip():
            c, rung, pc, word, _kind = line.split()
            base[c] = (pc, word)
    moved = regressed = new = 0
    for c, rung, pc, word, _kind in now:
        if c not in base:
            print(f"arm64 stops: {c} is not in the baseline, so this case is new")
            new += 1
            continue
        bpc, _ = base[c]
        if bpc == "-":
            continue
        if pc == "-":
            print(f"arm64 stops: {c} now differs where it used to stop at 0x{bpc}")
            regressed += 1
            continue
        if int(pc) < int(bpc):
            print(f"arm64 stops: {c} stops EARLIER than the baseline: 0x{pc} against 0x{bpc}, which is a regression")
            regressed += 1
        elif int(pc) > int(bpc):
            moved += 1
    print(f"arm64 stops: {len(now)} case(s) measured, {moved} stop later than the baseline, {regressed} regressed, {new} new")
    if regressed or new:
        print("arm64 stops: FAILED: the arms lost ground or a case appeared without a baseline line")
        return 1
    if moved:
        print("arm64 stops: the stops moved forward; update the baseline in the cut that moved them")
    else:
        print("arm64 stops: every case stops exactly where the baseline says")
    name_undecodable(now)
    return 0


def name_undecodable(now) -> None:
    """A stop on a word the disassembler cannot decode is a fact about the corpus, so it is named with its case rather than
    sitting inside a count."""
    import shutil
    mc = shutil.which("llvm-mc-14") or shutil.which("llvm-mc")
    if not mc:
        home = os.path.expanduser("~")
        for cand in (f"{home}/llvm/usr/bin/llvm-mc-14", f"{home}/llvm/usr/bin/llvm-mc"):
            if os.path.exists(cand):
                mc = cand
                break
    if not mc:
        print("arm64 stops: the disassembler is not on this host, so the stopping words are not named")
        return
    words = [(c, int(w)) for c, _r, _p, w, _k in now if w.isdigit()]
    text = "\n".join(
        "0x%02x 0x%02x 0x%02x 0x%02x" % tuple((w >> (8 * k)) & 0xFF for k in range(4)) for _, w in words
    ) + "\n"
    env = dict(os.environ)
    env.setdefault("LD_LIBRARY_PATH", os.path.expanduser("~/llvm/usr/lib/x86_64-linux-gnu"))
    out = subprocess.run([mc, "-disassemble", "-triple=aarch64"], input=text, capture_output=True, text=True, env=env)
    decoded = sum(1 for line in out.stdout.splitlines() if line.strip() and not line.strip().startswith("."))
    if decoded == len(words):
        print(f"arm64 stops: every stopping word disassembles ({len(words)} of {len(words)})")
        return
    # llvm-mc prints nothing for a word it cannot decode, so each word is asked about on its own and the case is named.
    print(f"arm64 stops: {len(words) - decoded} of {len(words)} stopping words do not disassemble, and they are named:")
    for case, w in words:
        one = "0x%02x 0x%02x 0x%02x 0x%02x\n" % tuple((w >> (8 * k)) & 0xFF for k in range(4))
        r = subprocess.run([mc, "-disassemble", "-triple=aarch64"], input=one, capture_output=True, text=True, env=env)
        if not any(line.strip() and not line.strip().startswith(".") for line in r.stdout.splitlines()):
            # A word the default triple refuses may be an extension the disassembler has to be told about, which is a fact
            # about the disassembler rather than about the corpus, so the extension is tried before the case is blamed.
            r2 = subprocess.run(
                [mc, "-disassemble", "-triple=aarch64", "-mattr=+lse"], input=one, capture_output=True, text=True, env=env
            )
            named = [l.strip() for l in r2.stdout.splitlines() if l.strip() and not l.strip().startswith(".")]
            if named:
                print(f"arm64 stops:   {case} stops on 0x{w:08x}, which is `{named[0]}` and needs +lse to disassemble")
            else:
                print(f"arm64 stops:   {case} stops on 0x{w:08x}, which no triple this host has will decode")


if __name__ == "__main__":
    sys.exit(main())
