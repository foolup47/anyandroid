#!/usr/bin/env python3
"""A commit that changes docs/DECISIONS.md appends one entry and nothing else, asserted before the commit.

Twice in two cuts an edit to the record was anchored on a phrase that recurs in earlier entries, and the replacement landed
in a landed entry instead of the one being written - once changing two entries' diff sections, once duplicating twenty-five
thousand lines. Both times the numstat row caught it, which means the row works, but both times the corruption survived into
a commit and cost a run to unwind (docs/DECISIONS.md entries 926 and 927). So the rule is asserted here, before the commit:

  * the diff to docs/DECISIONS.md is insert-only - no line of the base is deleted;
  * every inserted line sits after the base's own last entry header, so the change cannot land inside a landed entry;
  * the new entry's header appears exactly once in the file, so a duplicated entry is refused by name;
  * the line count grew by exactly the number of lines the diff adds.

usage: record-edit-guard.py [--base SHA] [--entry N]

What it does not establish: that the inserted text is correct. It is a guard against the edit landing in the wrong place, not
a proof that the place it landed is well written - the record rows own that.
"""
import re
import subprocess
import sys

RECORD = "docs/DECISIONS.md"
HEADER = re.compile(r"^## (\d+)\.", re.M)
HUNK = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")


def git(*args):
    done = subprocess.run(["git", *args], capture_output=True, text=True)
    return done.returncode, done.stdout


def main(argv):
    base = None
    entry = None
    args = list(argv[1:])
    while args:
        one = args.pop(0)
        if one == "--base":
            base = args.pop(0)
        elif one == "--entry":
            entry = args.pop(0)
        else:
            print("record edit guard: unknown argument {!r}".format(one))
            return 2
    failures = []

    def fail(message):
        print("record edit guard: FAILED: {}".format(message))
        failures.append(message)

    if base is None:
        rc, out = git("rev-parse", "HEAD^")
        if rc != 0:
            fail("there is no HEAD^ to compare against, so this cannot tell an append from a rewrite")
            return 1
        base = out.strip()
    rc, base_text = git("show", "{}:{}".format(base, RECORD))
    if rc != 0:
        fail("{} does not have {}".format(base, RECORD))
        return 1
    try:
        text = open(RECORD, encoding="utf-8").read()
    except OSError as error:
        fail("{} cannot be read: {}".format(RECORD, error))
        return 1

    # 1. Insert-only.
    rc, numstat = git("diff", "--numstat", base, "--", RECORD)
    if rc != 0:
        fail("git diff against {} failed".format(base))
        return 1
    fields = numstat.strip().split("\t") if numstat.strip() else []
    added = int(fields[0]) if fields and fields[0].isdigit() else 0
    deleted = int(fields[1]) if len(fields) > 1 and fields[1].isdigit() else 0
    if deleted:
        fail("the change deletes {} line(s) of {}: an entry is appended, and a landed entry is never rewritten".format(deleted, RECORD))

    # 2. Every inserted line sits after the base's last entry header.
    rc, diff = git("diff", "-U0", base, "--", RECORD)
    if rc != 0:
        fail("git diff -U0 against {} failed".format(base))
        return 1
    base_lines = base_text.splitlines()
    last_base_header = max((n for n, line in enumerate(base_lines, 1) if HEADER.match(line)), default=0)
    for line in diff.splitlines():
        found = HUNK.match(line)
        if found is None:
            continue
        start = int(found.group(1))
        if start <= last_base_header:
            fail(
                "an insertion starts at line {}, at or before the base's last entry header at line {}: the edit landed "
                "inside a landed entry".format(start, last_base_header)
            )

    # 3. The new entry's header appears exactly once.
    headers = [int(found.group(1)) for found in HEADER.finditer(text) if found]
    if entry is not None:
        count = headers.count(int(entry))
        if count != 1:
            fail("entry {} appears {} time(s) in {}, and an entry appears once".format(entry, count, RECORD))
        elif headers[-1] != int(entry):
            fail("entry {} is not the newest entry in {}".format(entry, RECORD))

    # 4. The line count grew by exactly what the diff adds.
    expected = len(base_lines) + added - deleted
    if len(text.splitlines()) != expected:
        fail(
            "the file has {} line(s), and the base plus the diff's {} added and {} deleted is {}: the working copy and the "
            "diff disagree".format(len(text.splitlines()), added, deleted, expected)
        )

    if failures:
        print("record edit guard: {} failure(s), so this change is not an append to the record".format(len(failures)))
        return 1
    print(
        "record edit guard: {} line(s) added and 0 deleted against {}, every insertion after the base's last entry header at "
        "line {}, and the file's line count is the base's plus the insertion".format(added, base[:12], last_base_header)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
