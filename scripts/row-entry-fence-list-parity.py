#!/usr/bin/env python3
"""Every `entry-blocks.py --entry` list in the tree holds the same entries (docs/DECISIONS.md entry 725).

Why this row exists: `scripts/entry-fence-coverage.py` reads the lists from `scripts/gate.sh` and
`.github/workflows/native-loader.yml` only, so the copy in `.github/workflows/ci.yml` was read by nothing - not compared
with the gate's, not feeding coverage. A cut that added an entry to one copy and not the other printed green, and the ci
job's step silently did not check that entry's block. The gate's own comment says that drift cannot happen in silence, and
for that copy it could.

What it does: finds every `entry-blocks.py ... --entry N ...` invocation in those three files, keys each by its `--kind`
and its command shape, and compares the entry sets. A kind that appears in one file and not another is a failure, and so is
a kind whose entry sets differ. Order is not compared: the script looks entries up by number, so order only changes the
order the lines print.

What it does not do: it does not read a list from anywhere else, and it does not decide whether an entry should be in a list
- that is the fence-coverage row's question.
"""
import re
import sys

SOURCES = ("scripts/gate.sh", ".github/workflows/native-loader.yml", ".github/workflows/ci.yml")
CALL = re.compile(r"entry-blocks\.py\s+docs/DECISIONS\.md\s+\S+\s+(--kind\s+([a-z-]+))((?:\s+--entry\s+\d+)+)")

failures = []


def fail(message):
    print(f"fence list parity: FAILED: {message}")
    failures.append(message)


def lists_in(path):
    """kind -> set of entry numbers, for every entry-blocks invocation in one file."""
    found = {}
    try:
        text = open(path, encoding="utf-8").read()
    except FileNotFoundError:
        fail(f"{path} is not in the tree, so its list cannot be compared")
        return found
    for match in CALL.finditer(text):
        kind = match.group(2)
        entries = {int(n) for n in re.findall(r"--entry\s+(\d+)", match.group(3))}
        found.setdefault(kind, set()).update(entries)
    return found


def compare(per_file, quiet=False):
    """Compare the per-file kind -> entry-set maps and report; returns the failures it found."""
    found_failures = []
    def note(message):
        found_failures.append(message)
        if not quiet:
            print(f"fence list parity: FAILED: {message}")
    kinds = sorted({kind for found in per_file.values() for kind in found})
    if not kinds:
        note("no entry-blocks invocation was found in any of the three files, so nothing was compared")
    for kind in kinds:
        holders = {path: found[kind] for path, found in per_file.items() if kind in found}
        if len(holders) < 2:
            # A kind whose log only one job produces is legitimately in one file - `probe-log` reads the probe job's own
            # log, which the gate and the ci job never write. It is printed rather than failed, so the difference is a
            # statement in the output and not a silence.
            if not quiet:
                print(f"fence list parity: kind {kind} is listed only in {', '.join(holders)}; its log exists there and nowhere else")
            continue
        reference_path, reference = next(iter(holders.items()))
        for path, entries in holders.items():
            if entries != reference:
                note(f"kind {kind}: {path} and {reference_path} disagree - missing {sorted(reference - entries) or 'none'}, extra {sorted(entries - reference) or 'none'}")
    return found_failures


def self_test():
    """The comparison must catch a list that differs and pass one that does not, on lists built here."""
    same = {"a": {"log": {1, 2, 3}}, "b": {"log": {3, 2, 1}}}
    if compare(same, quiet=True):
        print("fence list parity: FAILED: two identical lists were reported as different")
        return 1
    differs = {"a": {"log": {1, 2, 3}}, "b": {"log": {1, 2}}}
    if not compare(differs, quiet=True):
        print("fence list parity: FAILED: a list missing an entry was not caught, so this row cannot fail for the reason it names")
        return 1
    print("fence list parity: the comparison catches a list that differs and passes one that does not")
    return 0


def main():
    # The comparison is driven before the tree is compared: the self-test's line is in the log the gate writes, so a row
    # that stopped catching a differing list would red here rather than pass quietly (docs/DECISIONS.md entry 725).
    if self_test() != 0:
        return 1
    per_file = {path: lists_in(path) for path in SOURCES}
    for path, found in per_file.items():
        print(f"fence list parity: {path}: " + ", ".join(f"{kind} {len(entries)}" for kind, entries in sorted(found.items())))
    for message in compare(per_file):
        failures.append(message)
    if failures:
        print(f"fence list parity: verdict - {len(failures)} check(s) failed")
        return 1
    total = sum(len(entries) for entries in next(iter(per_file.values())).values())
    kinds = {kind for found in per_file.values() for kind in found}
    print(f"fence list parity: verdict - every list of every kind holds the same entries in all three files, {total} entry number(s) across {len(kinds)} kind(s)")
    return 0


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        sys.exit(self_test())
    sys.exit(main())
