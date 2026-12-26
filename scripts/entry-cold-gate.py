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
import subprocess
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
OWED = re.compile(r"^\s*" + re.escape("Cold gate: owed -"), re.M)
OWED_PREFIX = "Cold gate: owed -"
# An entry that changes no executable file declares that instead, and names the entry whose pass covers it.
NOT_APPLICABLE = "Cold gate: not applicable -"
COVERED_BY = re.compile(r"entry (\d+)")
# The declaration is one line, and only what that line says counts. The first version of the quoting rule searched the
# whole entry body, so entry 423's own prose - which quotes a wrong gate line while describing the mutation - satisfied
# the check for a declaration that quoted nothing, and with the log absent a stub declaration passed
# (docs/DECISIONS.md entry 424).
DECLARATION = re.compile(r"^\s*(?:\*\*)?Cold gate(?::|\*\*)")
QUOTED_ON_LINE = re.compile(r"`(gate: all rows passed \(\d+ rows, \d+ skipped[^`\n]*\))`")
PATH_AND_LINE = re.compile(r"(/tmp/cold[\w.-]*\.log)`?\s+line\s+(\d+)")


def check_strict(number, body):
    """Entry 423 on: the declaration line carries the path, the line number and the quote, and they have to agree."""
    line = None
    for candidate in body.splitlines():
        if DECLARATION.match(candidate):
            line = candidate
            break
    if line is None:
        return ("declares nothing", "entry %d has no line beginning 'Cold gate:', so it declares nothing" % number)
    # An entry that changes no executable file has no pass of its own to declare: it is covered by the pass of the entry that
    # does. It says so on its own line, naming that entry, and this checks the claim rather than believing it - the commits
    # whose message begins with this entry's number must touch nothing outside the record (docs/DECISIONS.md entry 798).
    if line.strip().startswith(NOT_APPLICABLE):
        reason = line.strip()[len(NOT_APPLICABLE):].strip()
        covering = COVERED_BY.search(line)
        if not reason:
            return ("declares nothing", "entry %d says the cold gate does not apply and gives no reason after '%s'" % (number, NOT_APPLICABLE))
        if not covering:
            return ("declares nothing", "entry %d says the cold gate does not apply and does not name the entry whose pass covers it" % number)
        touched = subprocess.run(
            ["git", "log", "--format=%H", "--grep", "^%d:" % number, "HEAD"], capture_output=True, text=True, encoding="utf-8"
        ).stdout.split()
        if not touched:
            return ("declares nothing", "entry %d says it changes no executable file and no commit here begins with its number" % number)
        for sha in touched:
            files = subprocess.run(["git", "show", "--name-only", "--format=", sha], capture_output=True, text=True, encoding="utf-8").stdout.split()
            outside = [f for f in files if f and f != DOC]
            if outside:
                return ("declares nothing", "entry %d says it changes no executable file and its commit %s changes %s" % (number, sha[:12], ", ".join(outside)))
        return ("not applicable", "entry %d changes no executable file and names entry %s as the pass that covers it" % (number, covering.group(1)))
    stripped = line.strip()
    if stripped.startswith(OWED_PREFIX):
        if stripped[len(OWED_PREFIX) :].strip():
            return ("owed", "entry %d's cold gate line declares the pass owed and gives its reason" % number)
        return (
            "declares nothing",
            "entry %d's cold gate line declares the pass owed and gives no reason after '%s'" % (number, OWED_PREFIX),
        )
    where = PATH_AND_LINE.search(line)
    quoted = QUOTED_ON_LINE.search(line)
    if not where:
        return ("declares nothing", "entry %d's cold gate line names no cold log and no line number" % number)
    if not quoted:
        return (
            "names a log and quotes nothing",
            "entry %d's cold gate line names %s line %s and quotes no gate line on that line, so it says where the log"
            " is and not what it found" % (number, where.group(1), where.group(2)),
        )
    log_path = where.group(1)
    line_number = int(where.group(2))
    if not os.path.exists(log_path):
        return ("shape only", "entry %d's cold gate line names %s line %d and quotes a gate line; that log is not on this"
                " host, so only the shape of the quote was checked" % (number, log_path, line_number))
    lines = open(log_path, errors="replace", encoding="utf-8").read().splitlines()
    if not 0 < line_number <= len(lines):
        return (
            "names a line the log does not have",
            "entry %d's cold gate line points at line %d and %s has %d lines"
            % (number, line_number, log_path, len(lines)),
        )
    actual = lines[line_number - 1].strip()
    if actual != quoted.group(1).strip():
        return (
            "quotes a line the log does not hold",
            "entry %d's cold gate line quotes '%s' and %s line %d holds '%s'"
            % (number, quoted.group(1).strip(), log_path, line_number, actual),
        )
    return ("compared", "entry %d's cold gate line names %s line %d and quotes it, and the log holds that line"
            % (number, log_path, line_number))


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else DOC
    text = open(path, encoding="utf-8").read()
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
        if number >= FIRST_QUOTING:
            result = check_strict(number, body)
            kind, sentence = result
            print("entry cold gate: " + sentence)
            if kind not in ("compared", "shape only", "owed"):
                problems.append((number, kind))
            continue
        named = NAMED.search(body)
        if named:
            print("entry cold gate: entry %d names its cold pass: %s" % (number, named.group(0).strip()))
            continue
        if OWED.search(body):
            print("entry cold gate: entry %d declares its cold pass owed" % number)
            continue
        # The docs-only case, in the loop the row actually runs: the strict reader above is the older path, and this is where
        # an entry with no pass of its own has to be accepted by the claim it makes (docs/DECISIONS.md entry 798).
        not_applicable = [l for l in body.splitlines() if l.strip().startswith(NOT_APPLICABLE)]
        if not_applicable:
            reason, covered = check_strict(number, body)
            if reason == "not applicable":
                print("entry cold gate: entry %d changes no executable file and is covered by %s" % (number, covered))
                continue
            print("entry cold gate: entry %d says the cold gate does not apply and %s" % (number, covered))
            problems.append((number, "declares nothing"))
            continue
        print(
            "entry cold gate: entry %d has no line beginning 'Cold gate:' naming a cold log and a line number, and no"
            " line beginning '%s' with a reason" % (number, OWED_PREFIX)
        )
        problems.append((number, "declares nothing"))
    # An entry that changes no executable file is a pass, not a problem: it is covered by the entry whose pass it names.
    covered = [n for n, kind in problems if kind == "not applicable"]
    problems = [(n, kind) for n, kind in problems if kind != "not applicable"]
    for n in covered:
        print("entry cold gate: entry %d changes no executable file and names the entry whose pass covers it" % n)
    if problems:
        by_kind = {}
        for number, kind in problems:
            by_kind.setdefault(kind, []).append(number)
        for kind, numbers in sorted(by_kind.items()):
            print(
                "entry cold gate: %d of %d checked entry(s) failed: %s (%s)"
                % (len(numbers), checked, ", ".join(str(n) for n in numbers), kind)
            )
        return 1
    # The bounds and the total, and the total is asserted: `checked` is every heading in this file at or after
    # FIRST_CHECKED, so the two must agree, and a record whose headings moved between the run that produced a log and the run
    # that reads it cannot pass quietly. The tree hash excludes this file - it holds the entry that states the hash - so a
    # tree can stay the same while the record under it changes, which is how a pass at one record certified a bundle carrying
    # another (docs/DECISIONS.md entry 805).
    total = len([h for h in heads if int(h.group(1)) >= FIRST_CHECKED])
    if total != checked:
        print(
            "entry cold gate: the record holds %d entry(s) from %d on and this run checked %d, so the subset is not the whole"
            % (total, FIRST_CHECKED, checked)
        )
        return 1
    print(
        "entry cold gate: %d of %d entry(s) checked from %d on, each names its cold pass or declares it owed"
        % (checked, total, FIRST_CHECKED)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
