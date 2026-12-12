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

import re
import sys

DECISIONS = "docs/DECISIONS.md"
LIST_SOURCES = ("scripts/gate.sh", ".github/workflows/native-loader.yml")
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


def exceptions_in():
    """(ceiling, {number: {kind}}) from scripts/entry-fence-exceptions.txt, and any defect in the file."""
    ceiling = None
    declared = {}
    defects = []
    try:
        text = open(EXCEPTIONS, encoding="utf-8").read()
    except OSError:
        return ceiling, declared, ["the exception file is missing: " + EXCEPTIONS]
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        if stripped.startswith("#"):
            match = re.match(r"#\s*ceiling\s+(\d+)\s*$", stripped)
            if match:
                ceiling = int(match.group(1))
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
    if ceiling is None:
        defects.append("the exception file has no `# ceiling N` line")
    return ceiling, declared, defects


def main():
    strict = "--strict" in sys.argv[1:]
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
    ceiling, declared, defects = exceptions_in()
    for number in sorted(declared):
        kinds = declared[number]
        if ceiling is not None and number > ceiling:
            defects.append("entry {} is declared above the ceiling {}".format(number, ceiling))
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
    for defect in defects:
        print("exception file: " + defect)
    if strict and (undeclared or defects):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
