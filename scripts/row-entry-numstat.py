#!/usr/bin/env python3
"""Does the newest entry's diff section state the diff the commit actually is?

Section 7 of an entry is a hand-carried figure: the author runs `git diff --numstat`, types the rows into prose, and nothing
compares them again. Six of those figures were wrong in three days, twice in the same section of the same cut, and one entry
listed eighteen files where its own commit touched twenty-one (docs/DECISIONS.md entry 716). So this row reads the section,
takes the base it names and the files and counts it states, runs the diff against that base at HEAD, and reds when a file is
missing, extra, or carries a different count.

Three mutations are built beside the real file and each has to red: a file dropped from the entry, a count changed, and a file
the diff does not touch. A section that names no base, or no files at all, is a failure rather than a silence.
"""
import re
import subprocess
import sys

RECORD = "docs/DECISIONS.md"
DIFF_SECTION = re.compile(r"^\*\*\d+[a-z]?\. The diff, as files and line counts\.\*\*(.*)$", re.M)
ROW = re.compile(r"`([^`]+)`\s+(\d+) added,\s*(\d+) deleted")
BINARY = re.compile(r"`([^`]+)`\s+binary")
BASE = re.compile(r"against ([0-9a-f]{7,40})")
ALLOWED = ("-",)

failures = []


def fail(msg):
    print(f"entry numstat: FAILED: {msg}")
    failures.append(msg)


def newest_entry(text):
    starts = [m.start() for m in re.finditer(r"^## \d+\.", text, re.M)]
    if not starts:
        return ""
    return text[starts[-1]:]


def stated(section):
    files = {}
    for path, added, deleted in ROW.findall(section):
        files[path] = (int(added), int(deleted))
    for path in BINARY.findall(section):
        files[path] = ALLOWED
    return files


def actual(base):
    out = subprocess.run(["git", "diff", "--numstat", base, "HEAD"], capture_output=True, text=True)
    if out.returncode != 0:
        return None, out.stderr.strip()
    files = {}
    for line in out.stdout.strip().splitlines():
        added, deleted, path = line.split("\t")
        files[path] = ALLOWED if added in ALLOWED else (int(added), int(deleted))
    return files, None


def check(text, label):
    entry = newest_entry(text)
    section_match = DIFF_SECTION.search(entry)
    if not section_match:
        fail(f"{label}: the newest entry has no diff section, so nothing says what the cut touches")
        return
    section = section_match.group(1)
    base_match = BASE.search(section)
    if not base_match:
        fail(f"{label}: the diff section names no base commit, so the diff it states cannot be recomputed")
        return
    base = base_match.group(1)
    if subprocess.run(["git", "cat-file", "-e", base + "^{commit}"], capture_output=True).returncode != 0:
        fail(f"{label}: the base it names, {base}, does not resolve in this repository")
        return
    said = stated(section)
    if not said:
        fail(f"{label}: the diff section states no file, so this row would be judging nothing")
        return
    real, error = actual(base)
    if real is None:
        fail(f"{label}: git could not diff against {base}: {error}")
        return
    for path in sorted(set(real) - set(said)):
        fail(f"{label}: {path} is in the diff against {base} and the entry does not state it")
    for path in sorted(set(said) - set(real)):
        fail(f"{label}: the entry states {path} and the diff against {base} does not touch it")
    for path in sorted(set(said) & set(real)):
        if said[path] != real[path]:
            fail(f"{label}: {path} is {real[path][0]} added and {real[path][1]} deleted in the diff and the entry says {said[path][0]} and {said[path][1]}")


def main():
    text = open(RECORD, encoding="utf-8").read()
    check(text, "the record")
    entry = newest_entry(text)
    section_match = DIFF_SECTION.search(entry)
    if not failures and section_match:
        said = stated(section_match.group(1))
        base = BASE.search(section_match.group(1)).group(1)
        print(f"entry numstat: the newest entry states {len(said)} file(s) and the diff against {base} touches exactly those, with the counts it states")

        # 1. A file dropped from the entry: the row is deleted rather than renamed. Renaming the path trips two loops at once -
        # the file is missing from the entry and a name the diff does not touch appears in it - so it cannot show which loop
        # caught it, and the verifier measured that the "does not state it" loop survives being deleted (docs/DECISIONS.md
        # entry 717). A deleted row trips exactly one loop, and this case requires exactly one failure and the right words.
        # A single-file entry cannot show that loop alone: deleting its only row leaves a section that states no file, which
        # trips the "states no file" check at the same time, and the row measured that on entry 768, whose whole cut is one
        # file (docs/DECISIONS.md entry 768). Saying the loop is unproven is the honest outcome; failing the entry because
        # the mutation cannot be built is the row failing for a reason it does not name.
        first = next(iter(said))
        # A single-file entry cannot show the missing-file loop alone: deleting its only row leaves a section that states no
        # file, which trips two checks at once. The row measured that on entry 768, whose whole cut is one file, so the
        # deletion case is skipped there with a line that says the loop is unproven - failing the entry because the mutation
        # cannot be built is the row failing for a reason it does not name (docs/DECISIONS.md entry 768).
        if len(said) < 2:
            print(
                "entry numstat: the entry states one file, so deleting its only row leaves a section that states no file and "
                "trips two checks at once; the missing-file loop is unproven on this entry and this line says so"
            )
        else:
            at = text.rindex(section_match.group(0))
            section_text = section_match.group(0)
            row_text = f"`{first}` {said[first][0]} added, {said[first][1]} deleted; " if said[first] != ALLOWED else f"`{first}` binary, which git reports as `-` for both counts; "
            if row_text not in section_text:
                row_text = f"`{first}` {said[first][0]} added, {said[first][1]} deleted"
            dropped = text[:at] + text[at:].replace(row_text, "", 1)
            before = len(failures)
            check(dropped, "a mutated record")
            produced = failures[before:]
            del failures[before:]
            if not produced:
                fail("an entry that omits a file the diff touches was accepted")
            elif len(produced) != 1 or "the entry does not state it" not in produced[0]:
                fail(f"deleting a row did not fail on the missing-file check alone: {produced}")
            else:
                print("entry numstat: deleting a row is refused by the missing-file check alone, which is the loop it proves")

        # 2. A count changed.
        added, deleted = said[first]
        at = text.rindex(section_match.group(0))
        bumped = text[:at] + text[at:].replace(f"`{first}` {added} added, {deleted} deleted", f"`{first}` {added + 1} added, {deleted} deleted", 1)
        before = len(failures)
        check(bumped, "a mutated record")
        if len(failures) == before:
            fail("an entry with a count that disagrees with the diff was accepted")
        else:
            print("entry numstat: an entry whose count disagrees with the diff is refused")
        del failures[before:]

        # 3. A file the diff does not touch.
        at = text.rindex(section_match.group(0))
        extra = text[:at] + text[at:].replace(section_match.group(0), section_match.group(0) + "; `no/such/file` 1 added, 0 deleted", 1)
        before = len(failures)
        check(extra, "a mutated record")
        if len(failures) == before:
            fail("an entry naming a file the diff does not touch was accepted")
        else:
            print("entry numstat: an entry naming a file the diff does not touch is refused")
        del failures[before:]

    if failures:
        print(f"entry numstat: {len(failures)} failure(s)")
        return 1
    print("entry numstat: the entry's diff section and the commit's own diff agree file for file and count for count")
    return 0


if __name__ == "__main__":
    sys.exit(main())
