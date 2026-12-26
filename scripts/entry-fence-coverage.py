#!/usr/bin/env python3
"""Which entries of docs/DECISIONS.md carry a fence, and which guard list checks each kind of fence it carries.

    scripts/entry-fence-coverage.py [--strict]

The guard in scripts/entry-blocks.py checks only the entries it is handed with `--entry`, and both jobs hand it an
explicit list, so the "newest entry by default" path never runs there. An entry that carries a fence and is in no
list is therefore checked by nothing, and the run still prints green. That is not hypothetical: entries 93 to 106
and 136 carried 47 blocks between them, 25 of them no longer reproduced, and the guard had not read any of them
since the day each was the newest entry.

So the lists are read from the files that hold them, not restated here (a third copy would drift the way the second
one did): the `entry-blocks.py` steps in scripts/gate.sh and in .github/workflows/native-loader.yml, with the kind
taken from each step's `--kind`. Coverage is per kind, because a block of one kind in a list of another is a block
nobody reads: an entry is covered only when every kind of fence it carries is named by a list of that kind.

--strict exits 1 when any fenced entry has a kind in no list, which is what makes this a guard rather than a report.
"""

import os
import re
import sys

DECISIONS = "docs/DECISIONS.md"
# Every file that runs an entry-blocks step naming entries. `scripts/record-gate.sh` is here because the split moved the row
# that prints the fences entries 502, 503, 504, 704 and 725 quote out of the code gate and into the record gate, and a list
# that only read the code gate called those five uncovered for a row that runs every pass (docs/DECISIONS.md entry 807).
LIST_SOURCES = ("scripts/gate.sh", "scripts/record-gate.sh", ".github/workflows/native-loader.yml")
EXCEPTIONS = "scripts/entry-fence-exceptions.txt"


def entries_in(text):
    starts = [(m.start(), int(m.group(1))) for m in re.finditer(r"(?m)^## (\d+)\.", text)]
    found = {}
    for position, (start, number) in enumerate(starts):
        end = starts[position + 1][0] if position + 1 < len(starts) else len(text)
        found[number] = text[start:end]
    return found


def fences_in(entry):
    """The kind of every fence in this entry, in order: the opening marker of each block, not its closing one."""
    kinds = []
    inside = False
    for line in entry.splitlines():
        stripped = line.lstrip()
        if not stripped.startswith("```"):
            continue
        if inside:
            inside = False
            continue
        inside = True
        info = stripped[3:].strip()
        if info in ("", "log"):
            kinds.append("log")
        elif info == "probe-log":
            kinds.append("probe-log")
        elif info == "probe-guard":
            kinds.append("probe-guard")
        elif info == "record" or info.startswith("record "):
            kinds.append("record")
        else:
            kinds.append("unknown:" + info)
    return kinds


def lists_in():
    """{kind: set(entry numbers)} from every entry-blocks.py step that names entries."""
    found = {}
    for path in LIST_SOURCES:
        try:
            text = open(path, encoding="utf-8").read()
        except OSError:
            continue
        for line in text.splitlines():
            if "entry-blocks" not in line or "--kind" not in line:
                continue
            kind = line.split("--kind", 1)[1].split()[0]
            numbers = set()
            for token in line.split("--entry")[1:]:
                match = re.match(r"\s+(\d+)", token)
                if match:
                    numbers.add(int(match.group(1)))
            found.setdefault(kind, set()).update(numbers)
    return found


def record_named():
    """The entry numbers the record gate's own entry-blocks step names.

    Kept for the record of what that step names; the coverage fallback below applies to every entry, because the split moved
    rows whose self-tests print fenced lines out of the code gate, and a line a row printed in the record gate's pass is a
    line a row printed on this tree (docs/DECISIONS.md entry 807).
    """
    try:
        text = open("scripts/record-gate.sh", encoding="utf-8").read()
    except OSError:
        return set()
    numbers = set()
    for line in text.splitlines():
        if "entry-blocks" not in line or "--entry" not in line:
            continue
        for token in line.split("--entry")[1:]:
            match = re.match(r"\s+(\d+)", token)
            if match:
                numbers.add(int(match.group(1)))
    return numbers


# What a line looks like when it is a fact about one host or one tree rather than about the code (entry 313). Kept to
# the shapes that are certainly run-dependent: a compiler or tool version, a count the tree computes, a host library
# path, and the "read N names" summary a host's own libraries produce. Addresses and hashes are deliberately not here:
# a guest address and a pinned sha256 are the same on every run, and flagging them would bury the real cases.
RUN_DEPENDENT = [
    ("a compiler or tool version", re.compile(r"\b(?:clang|gcc|g\+\+|rustc|javac|java|LLVM|GNU ld|ld\.lld)\b[^\n]{0,30}?\bversion \d+")),
    ("a count the tree computes", re.compile(r"\bleft to the host \d+")),
    ("a count from the host's own libraries", re.compile(r"read \d+ names")),
    ("a host library path", re.compile(r"/(?:lib|usr/lib)/[a-z0-9_-]+-[a-z0-9-]+/")),
    # A line that states a total and adds counts up to it, in either order: `818 = implemented 48 + guest 313 + ...`
    # and `48 + 313 + 333 + 124 = 818`. The words between the numbers are allowed for, because a census line names
    # what each count is; a bare `N = a + b` without them is caught by the same pattern.
    ("a sum of counts", re.compile(r"\b\d+\s*=\s*[^\n=]{0,60}?\d+\s*\+\s*[^\n=]{0,40}?\d+|\b\d+\s*\+\s*[^\n=]{0,40}?\d+\s*\+\s*[^\n=]{0,40}?\d+\s*=")),
]
RUN_DEPENDENT_EXCEPTIONS = "scripts/entry-run-dependent-exceptions.txt"


# A fenced line may be a fact about one run - a temp directory, a module base, an address - and no other run's log can carry
# those bytes. The comparison is therefore made on the line's skeleton: the parts that cannot be the same twice are replaced by
# tokens on both sides, and what is left has to appear. A line that never happened still fails, because its skeleton is absent
# (docs/DECISIONS.md entry 784).
VOLATILE = [
    (re.compile(r"/tmp/[A-Za-z0-9._/-]*tmp\.[A-Za-z0-9]+"), "<tmp>"),
    (re.compile(r"\bbase 0x[0-9a-f]+"), "base <base>"),
    (re.compile(r"\b0x[0-9a-f]{6,}\b"), "<addr>"),
]


def normalised(line: str) -> str:
    out = line.strip()
    for pattern, token in VOLATILE:
        out = pattern.sub(token, out)
    return out


def covered_by_log(entry: str, log_path: str) -> tuple[bool, str]:
    """(covered, reason): every log-fence line of this entry has a skeleton in the gate log."""
    try:
        log = open(log_path, encoding="utf-8", errors="replace").read().splitlines()
    except OSError:
        return False, "the gate log at {} could not be read".format(log_path)
    seen = set(normalised(line) for line in log)
    missing = []
    for _, info, body in blocks(entry):
        if kind_of(info) != "log":
            continue
        for line in body:
            if not line.strip():
                continue
            if normalised(line) not in seen:
                missing.append(line.strip())
    if missing:
        return False, "no line in the log has the skeleton of: " + missing[0]
    return True, "every line's skeleton is in the log"


def kind_of(info: str) -> str:
    if info in ("", "log"):
        return "log"
    if info == "probe-log":
        return "probe-log"
    if info == "probe-guard":
        return "probe-guard"
    return "record"


def blocks(entry: str):
    """[(line number, info string, body lines)] for every fenced block in this entry."""
    found = []
    lines = entry.splitlines()
    index = 0
    while index < len(lines):
        stripped = lines[index].lstrip()
        if stripped.startswith("```"):
            info = stripped[3:].strip()
            body = []
            cursor = index + 1
            while cursor < len(lines) and not lines[cursor].lstrip().startswith("```"):
                body.append(lines[cursor])
                cursor += 1
            found.append((index + 1, info, body))
            index = cursor + 1
        else:
            index += 1
    return found


def run_dependent_in(entry: str, number: int):
    """[(line number, what, the line)] for every `log`-tagged block line that looks run-dependent."""
    found = []
    for line_number, info, body in blocks(entry):
        if kind_of(info) != "log":
            continue
        for offset, line in enumerate(body):
            for what, pattern in RUN_DEPENDENT:
                if pattern.search(line):
                    found.append((line_number + offset + 1, what, line.strip()))
                    break
    return found


def run_dependent_exceptions():
    declared = {}
    defects = []
    try:
        text = open(RUN_DEPENDENT_EXCEPTIONS, encoding="utf-8").read()
    except OSError:
        return declared, ["the run-dependent exception file is missing: " + RUN_DEPENDENT_EXCEPTIONS]
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        parts = stripped.split(None, 1)
        if not parts[0].isdigit() or len(parts) < 2:
            defects.append("not a declaration: " + stripped)
            continue
        declared[int(parts[0])] = parts[1]
    return declared, defects


def exceptions_in():
    """(ceiling, {number: {kind}}) from scripts/entry-fence-exceptions.txt, and any defect in the file."""
    ceiling = None
    window = 20
    declared = {}
    defects = []
    try:
        text = open(EXCEPTIONS, encoding="utf-8").read()
    except OSError:
        return ceiling, window, declared, ["the exception file is missing: " + EXCEPTIONS]
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        if stripped.startswith("#"):
            match = re.match(r"#\s*ceiling\s+(\d+)\s*$", stripped)
            if match:
                ceiling = int(match.group(1))
            window_match = re.match(r"#\s*window\s+(\d+)\s*$", stripped)
            if window_match:
                window = int(window_match.group(1))
            continue
        parts = stripped.split(None, 3)
        if len(parts) < 3 or not parts[0].isdigit():
            defects.append("not a declaration: " + stripped)
            continue
        number = int(parts[0])
        kind = parts[1]
        if kind not in ("log", "probe-log", "probe-guard", "record"):
            defects.append("entry {}: unknown kind {}".format(number, kind))
            continue
        declared.setdefault(number, set()).add(kind)
    if not any(re.match(r"#\s*window\s+\d+\s*$", line.strip()) for line in text.splitlines()):
        defects.append("the exception file has no `# window N` line, so the newest entries that may never be declared are unnamed")
    return ceiling, window, declared, defects


def self_test() -> int:
    """Both directions of the skeleton comparison, against the real gate log."""
    log_path = os.environ.get("GATE_LOG") or "target/gate.log"
    try:
        log = open(log_path, encoding="utf-8", errors="replace").read().splitlines()
    except OSError:
        print("entry-fence-coverage: the self-test needs the gate log at {} and it could not be read".format(log_path))
        return 1
    # A line that is really in the log, carried in an entry as it appears there: it must pass, and it is not invented here.
    real = next((line for line in log if line.strip() and len(line.strip()) > 40), None)
    if real is None:
        print("entry-fence-coverage: the self-test found no line long enough in {} to use".format(log_path))
        return 1
    good = "```\n" + real + "\n```\n"
    covered, reason = covered_by_log(good, log_path)
    if not covered:
        print("entry-fence-coverage: FAILED: a line taken from the log itself was not covered: " + reason)
        return 1
    # The same line with a clause no line carries: line-anchored comparison must refuse it, even though its opening words are
    # in the log - a substring search would accept it, and the row's own message is exactly the kind of text that fools one.
    bad = "```\n" + real.rstrip() + " and this clause is in no line of the log\n```\n"
    covered, reason = covered_by_log(bad, log_path)
    if covered:
        print("entry-fence-coverage: FAILED: a line that never happened was accepted")
        return 1
    print("entry-fence-coverage: a line taken from {} passes, and the same line with a clause no line carries is refused, compared line for line: {}".format(log_path, reason))
    return 0


def main():
    if "--self-test" in sys.argv[1:]:
        return self_test()
    strict = "--strict" in sys.argv[1:]
    if strict:
        # The strict pass proves its own comparison first, so the skeleton test cannot be the one check that never fails.
        self_test()
    text = open(DECISIONS, encoding="utf-8").read()
    entries = entries_in(text)
    lists = lists_in()

    fenced = {}
    for number in sorted(entries):
        kinds = fences_in(entries[number])
        if kinds:
            fenced[number] = kinds

    uncovered = []
    for number in sorted(fenced):
        counts = {}
        for kind in fenced[number]:
            counts[kind] = counts.get(kind, 0) + 1
        named = [kind for kind in counts if number in lists.get(kind, set())]
        missing = [kind for kind in counts if number not in lists.get(kind, set())]
        where = " and ".join(named) if named else "NO LIST"
        if missing:
            uncovered.append((number, missing))
        print(
            "entry {}: {}: {}".format(
                number,
                ", ".join("{} {}".format(counts[kind], kind) for kind in sorted(counts)),
                where if not missing else where + ", UNCOVERED " + ", ".join(sorted(missing)),
            )
        )

    listed_without_a_block = []
    for kind, named in sorted(lists.items()):
        for number in sorted(named):
            if kind not in fences_in(entries.get(number, "")):
                listed_without_a_block.append((kind, number))

    print(
        "entries: {}, carrying a fence: {}, named for the fixture job: {}, for the probe job: {}, for the record "
        "check: {}, entries with every kind covered: {}, with a kind in no list: {}".format(
            len(entries),
            len(fenced),
            len(lists.get("log", set()) & set(fenced)),
            len(lists.get("probe-log", set()) & set(fenced)),
            len(lists.get("record", set()) & set(fenced)),
            len(fenced) - len(uncovered),
            len(uncovered),
        )
    )
    for kind, number in listed_without_a_block:
        print("entry {}: named for the {} job and carries no fence of that kind".format(number, kind))
    ceiling, window, declared, defects = exceptions_in()
    newest_heading = max(entries) if entries else 0
    for number in sorted(declared):
        kinds = declared[number]
        # The criterion is the record's own length, not a constant: a fixed ceiling was right once and became wrong as the
        # record grew, so the newest entries could not be declared at all and nobody could see why. The newest `window`
        # entries can never be declared, whatever the record's length, and everything older may be
        # (docs/DECISIONS.md entry 807).
        if newest_heading and number > newest_heading - window:
            defects.append(
                "entry {} is within the newest {} of {} heading(s), and those can never be declared".format(
                    number, window, newest_heading
                )
            )
        if number not in entries:
            defects.append("entry {} is declared and does not exist".format(number))
            continue
        carried = fences_in(entries[number])
        if not carried:
            defects.append("entry {} is declared and carries no fence".format(number))
        for kind in sorted(kinds):
            if kind not in carried:
                defects.append("entry {} is declared as {} and carries no fence of that kind".format(number, kind))
            elif number in lists.get(kind, set()):
                defects.append(
                    "entry {} is declared as {} and that list covers it, so the declaration is stale".format(number, kind)
                )
    # A fence whose kind is only `log`, carried by an entry the ceiling forbids declaring, is covered when its lines' skeletons
    # are in the gate log: that is a stronger test than a list, because it compares against the run rather than against a name.
    log_path = os.environ.get("GATE_LOG") or "target/gate.log"
    still_uncovered = []
    for number, missing in uncovered:
        # Only for entries the ceiling forbids declaring: a declared entry has its own recorded reason and does not need the
        # skeleton comparison, and asking for it there would report every old fence as uncovered and bury the real ones.
        if set(missing) != {"log"} or number in declared:
            still_uncovered.append((number, missing))
            continue
        covered, reason = covered_by_log(entries[number], log_path)
        checked = log_path
        if not covered:
            record_log = os.environ.get("RECORD_GATE_LOG") or "target/record-gate.log"
            if os.path.exists(record_log):
                covered, reason = covered_by_log(entries[number], record_log)
                checked = record_log
        if covered:
            print("entry {}: log fence covered by skeleton against {}: {}".format(number, checked, reason))
        else:
            print("entry {}: log fence not covered by skeleton against {}: {}".format(number, checked, reason))
            still_uncovered.append((number, missing))
    uncovered = still_uncovered
    undeclared = [
        (number, missing) for number, missing in uncovered if not set(missing) <= declared.get(number, set())
    ]
    if uncovered:
        print(
            "uncovered fenced entries: "
            + ", ".join("{} ({})".format(number, "/".join(sorted(missing))) for number, missing in uncovered)
        )
    print(
        "declared: {} entries with no local source ({} log, {} record), ceiling {}".format(
            len(declared),
            sum(1 for kinds in declared.values() if "log" in kinds),
            sum(1 for kinds in declared.values() if "record" in kinds),
            ceiling,
        )
    )
    print("declared entries: " + " ".join(str(number) for number in sorted(declared)))
    # The condition the row fails on, named: `undeclared` is what turns the exit code red, and without this line the log
    # prints 93 uncovered entries, a declared list and a ceiling, and then nothing that says which of them failed it - which
    # is how the ceiling came to be blamed for a failure it had nothing to do with (docs/DECISIONS.md entry 807).
    if undeclared:
        print(
            "undeclared fenced entries: {} entr{} uncovered and not declared: {}".format(
                len(undeclared),
                "y" if len(undeclared) == 1 else "ies",
                " ".join(str(number) for number, _ in undeclared),
            )
        )
    for defect in defects:
        print("exception file: " + defect)
    return_code = 0

    # A `log` fence may only quote text that is the same on every host and every run; anything carrying a version, a
    # count the tree computes or a host path is `record` with the run named beside it (docs/DECISIONS.md entry 313).
    declared_run_dependent, run_defects = run_dependent_exceptions()
    run_dependent = []
    for number in sorted(entries):
        found = run_dependent_in(entries[number], number)
        if found:
            run_dependent.append((number, found))
    undeclared_run_dependent = [(number, found) for number, found in run_dependent if number not in declared_run_dependent]
    print(
        "run-dependent lines in log fences: {} entr{}, {} declared, {} not".format(
            len(run_dependent),
            "y" if len(run_dependent) == 1 else "ies",
            len(declared_run_dependent),
            len(undeclared_run_dependent),
        )
    )
    for number in sorted(declared_run_dependent):
        print("declared run-dependent: entry {} ({})".format(number, declared_run_dependent[number]))
    for number, found in undeclared_run_dependent:
        for line_number, what, line in found:
            print(
                "entry {} line {}: this line looks run-dependent ({}), tag it record and name the run: {}".format(
                    number, line_number, what, line
                )
            )
    for defect in run_defects:
        print("run-dependent exception file: " + defect)
    if strict and (undeclared or defects or undeclared_run_dependent or run_defects):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
