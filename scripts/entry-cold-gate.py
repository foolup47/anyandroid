#!/usr/bin/env python3
"""Every entry says where its cold gate is, or declares that it is owed.

The defect this exists for: two bundles in a row were cut with a cold pass that existed only in a message to the person
who asked for it, and the entry a reader opens said nothing about it. A sentence I have to remember to write is a
sentence I will forget, so the record is checked instead of remembered.

The first version of this check was wrong in the way that matters: it accepted any entry that mentioned a cold pass near
the word "owed", so a paragraph about the checker satisfied it. Both branches are now explicit and matched per line:

* a line naming a cold log path and a line number, e.g. `/tmp/cold397.log line 3854`;
* a line that begins with the fixed declaration `Cold gate: owed -` and says why.

The checker prints which branch matched for every entry it checks, so a reader of its output can see it did work rather
than trusting a summary line (docs/DECISIONS.md entry 400).

Entries written before this check existed are not rewritten - entries are append-only - so the check starts at the entry
that introduced it, and that boundary is a constant here rather than a memory.
"""
import os
import re
import sys

FIRST_CHECKED = 397
# From this entry on the declaration also has to quote the gate line it points at, and when that log is on this host the
# quoted line has to be the line the log actually holds at that number. Entry 422 shipped a declaration naming a line and
# saying nothing about what it found, and this check accepted it because it only looked for the phrase - a check that
# cannot fail (docs/DECISIONS.md entry 423).
FIRST_QUOTING = 423
DOC = "docs/DECISIONS.md"

HEADING = re.compile(r"^## (\d+)\. ", re.M)
# The path is usually written inside backticks, so a closing backtick between the path and the words "line N" is part of
# the shape rather than a mismatch.
# The line has to be the declaration itself, beginning with the words `Cold gate`, and to hold the path and the line
# number: a paragraph that quotes a path in passing is not a declaration, which is the defect this check was rewritten
# for (docs/DECISIONS.md entry 400).
NAMED = re.compile(r"^\s*(?:\*\*)?Cold gate(?::|\*\*)?[^\n]*?/tmp/cold[\w.-]*\.log`?\s+line\s+\d+", re.M)
# The gate's own last line, as scripts/gate-step.sh prints it: the shape a declaration has to quote.
QUOTED_GATE = re.compile(r"gate: all rows passed \(\d+ rows, \d+ skipped[^`\n]*\)")
OWED_PREFIX = "Cold gate: owed -"
OWED = re.compile(r"^\s*" + re.escape(OWED_PREFIX), re.M)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DOC
    text = open(path).read()
    heads = list(HEADING.finditer(text))
    if not heads:
        print("entry cold gate: %s defines no entry, so nothing can be checked" % path)
        return 1
    problems = []
    checked = 0
    for index, head in enumerate(heads):
        number = int(head.group(1))
        if number < FIRST_CHECKED:
            continue
        end = heads[index + 1].start() if index + 1 < len(heads) else len(text)
        body = text[head.start() : end]
        checked += 1
        named = NAMED.search(body)
        if named:
            if number >= FIRST_QUOTING:
                quoted = QUOTED_GATE.search(body)
                if not quoted:
                    print(
                        "entry cold gate: entry %d names its cold pass and quotes no gate line, so the declaration says"
                        " where the log is and not what it found" % number
                    )
                    problems.append(number)
                    continue
                line_number = int(re.search(r"line\s+(\d+)", named.group(0)).group(1))
                log_path = re.search(r"(/tmp/cold[\w.-]*\.log)", named.group(0)).group(1)
                if os.path.exists(log_path):
                    lines = open(log_path, errors="replace").read().splitlines()
                    actual = lines[line_number - 1] if 0 < line_number <= len(lines) else ""
                    if actual.strip() != quoted.group(0).strip():
                        print(
                            "entry cold gate: entry %d quotes '%s' and %s line %d holds '%s'"
                            % (number, quoted.group(0).strip(), log_path, line_number, actual.strip())
                        )
                        problems.append(number)
                        continue
                    print(
                        "entry cold gate: entry %d quotes %s line %d, which holds that line"
                        % (number, log_path, line_number)
                    )
                else:
                    print(
                        "entry cold gate: entry %d quotes a gate line; %s is not on this host, so only its shape was"
                        " checked" % (number, log_path)
                    )
                continue
            print("entry cold gate: entry %d names its cold pass: %s" % (number, named.group(0).strip()))
            continue
        if OWED.search(body):
            print("entry cold gate: entry %d declares its cold pass owed" % number)
            continue
        problems.append(number)
    for number in problems:
        print(
            "entry cold gate: entry %d says neither where its cold pass is nor, on a line beginning '%s', that it is owed"
            % (number, OWED_PREFIX)
        )
    if problems:
        print(
            "entry cold gate: %d of %d checked entry(s) say nothing about a cold pass"
            % (len(problems), checked)
        )
        return 1
    print(
        "entry cold gate: %d entry(s) checked from %d on, each names its cold pass or declares it owed"
        % (checked, FIRST_CHECKED)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
