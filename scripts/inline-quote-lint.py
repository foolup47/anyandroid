#!/usr/bin/env python3
"""An inline backticked span is a name, a path or a member. A line that was printed belongs in a fenced block.

    scripts/inline-quote-lint.py docs/DECISIONS.md <log> [--strict]

Why: the block guard reads fenced blocks, so a quote written inline in a paragraph is read by nothing. Entry 137
carried `94 names to trap a, 94 to trap b` where the row printed `run 1: 94 names bound to trap a, 94 to trap b`:
one word dropped, no fence, no guard, green. A guard defines what green means, and a defect outside the guard does
not make green wrong, it makes green narrower than a reader assumes.

What this row fails on: a span that contains a space and is a whole line of the log it is given. That is the one
shape that is unambiguously a printed line living outside a fence, and it is a real oracle rather than a heuristic
about what a log line looks like. Two earlier shapes were tried and thrown out: a colon-space bound and a length
bound flagged 465 and 1,029 spans, because this file uses inline backticks for commands, exception messages and
wrapped code, all of which contain spaces. A row that flags 56% of the file is a description of the file's style.

What it does not fail on, and this is the gap the rule covers rather than the row: an abridged or altered copy.
`94 names to trap a, 94 to trap b` is not a whole line of any log and was never flagged by this row; it was found
by a reader. So the mechanical check covers the copy and the rule covers the edit, and the row prints its counts
on every run so that the difference stays visible instead of being implied by a green line.

Spans are read across the whole prose, not line by line: 235 lines of this file carry an odd number of backticks
because long spans wrap, and a per-line reader turns the text between two spans into a span of its own. Lines are
buffered until their backticks balance, then tokenized.

A span of nothing but spaces is not read as a quote, and the count of them is printed on every run. Why: rows indent
captured output with `sed 's/^/  /'`, so a blank line inside a capture arrives as a line of spaces, and an entry that
writes a span of spaces to show an indent matched one of them - the row went red for entries 149, 220 and 249 on the
chunks whose captures happened to hold that many spaces, and green on the ones whose did not. A blank line is in every
log and a span of spaces names no output, so a match between the two is evidence of nothing: the lint refuses that
comparison rather than the log being made to stop carrying blanks (docs/DECISIONS.md entry 529).
"""

import sys


def prose_blocks(text):
    """(first line number, joined text) for each run of prose lines whose backticks balance."""
    blocks = []
    inside = False
    buffer = []
    start = None
    ticks = 0
    for number, line in enumerate(text.splitlines(), 1):
        if line.lstrip().startswith("```"):
            inside = not inside
            continue
        if inside:
            continue
        if start is None:
            start = number
        buffer.append(line)
        ticks += line.count("`")
        if ticks % 2 == 0:
            blocks.append((start, "\n".join(buffer)))
            buffer = []
            start = None
            ticks = 0
    if buffer:
        blocks.append((start, "\n".join(buffer)))
    return blocks


def entries_in(text):
    import re

    starts = [(m.start(), int(m.group(1))) for m in re.finditer(r"(?m)^## (\d+)\.", text)]
    found = {}
    for position, (start, number) in enumerate(starts):
        end = starts[position + 1][0] if position + 1 < len(starts) else len(text)
        found[number] = text[start:end]
    return found


def main():
    arguments = [a for a in sys.argv[1:] if not a.startswith("--")]
    strict = "--strict" in sys.argv[1:]
    if len(arguments) != 2:
        print("usage: inline-quote-lint.py docs/DECISIONS.md <log> [--strict]")
        return 2
    text = open(arguments[0], encoding="utf-8").read()
    log_lines = set(open(arguments[1], encoding="utf-8", errors="replace").read().splitlines())

    entry_of_line = {}
    for number, body in entries_in(text).items():
        for line in body.splitlines():
            entry_of_line.setdefault(line, number)

    spans = []
    for start, block in prose_blocks(text):
        for span in block.split("`")[1::2]:
            spans.append((start, span.replace("\n", "")))

    # A span of nothing but spaces is not a quote: it names no output, and an indented blank line is in every captured log,
    # so a match between the two is evidence of nothing (docs/DECISIONS.md entry 529).
    blank = [s for s in spans if s[1].strip() == ""]
    quoted = [s for s in spans if s[1].strip() != ""]
    with_space = [s for s in quoted if " " in s[1]]
    colon = [s for s in quoted if ": " in s[1]]
    long = [s for s in quoted if " " in s[1] and len(s[1]) > 40]
    flagged = [(line, span) for line, span in with_space if span in log_lines]

    flagged_entries = {}
    for line, span in flagged:
        source = text.splitlines()[line - 1] if line - 1 < len(text.splitlines()) else ""
        flagged_entries.setdefault(entry_of_line.get(source, 0), []).append((line, span))

    for entry in sorted(flagged_entries):
        for line, span in flagged_entries[entry]:
            print("entry {}: line {} is a whole line of the log outside a fence: {}".format(entry, line, span[:140]))

    print(
        "inline spans: {}, blank spans not read as quotes: {}, with a space: {}, with a colon and a space: {}, with a "
        "space and longer than 40 characters: {}, whole log lines outside a fence: {}".format(
            len(spans), len(blank), len(with_space), len(colon), len(long), len(flagged)
        )
    )
    if strict and flagged:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
