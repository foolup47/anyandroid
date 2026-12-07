#!/usr/bin/env python3
"""Every fenced block in an entry of docs/DECISIONS.md has to appear in the log it came from.

    scripts/entry-blocks.py docs/DECISIONS.md /path/to/a/log --kind log|probe-log [--entry N ...]

Two kinds, because two jobs print the lines the entries quote. A fence written bare (or with the info string
`log`) is checked against the fixture job's log, which is where every block written before entry 104 came from.
A fence whose info string is `probe-log` is checked against the probe job's log, which is where the lines a
Windows host prints live. `--kind` is required and has no default: a job that forgets it fails instead of
silently checking the other job's log. Only blocks of the requested kind are checked, and the line this prints
names the kind and counts the blocks it did not check, so one job's line still shows the whole picture.

Which entry: the newest one by default, and any entry by number with `--entry N`, repeatable. The default was
the only option until entry 107, and it is what let entry 105 go wrong twice over: the guard moved to the newest
entry as soon as a newer one existed, so a block written while the row ran in one place, against a log from
another environment, was never read again by anything (docs/DECISIONS.md entries 105, 106 and 107). A block a
job depends on is now named by that job's step, so it stays checked.

Why any of this exists: four entries quoted a block that was shorter than the number beside it (entries 84, 86,
93 and 97), and each time the block read as verbatim while being abridged. The check is mechanical now: a block
that is not in the log, somewhere, fails, and the failure names the line the block starts on and its first line.
A block that legitimately comes from an earlier row still passes, because the whole log is searched, not the
region around one row.
"""

import re
import sys


def parse_arguments() -> tuple:
    arguments = sys.argv[1:]
    kind = None
    entries = []
    while "--entry" in arguments:
        at = arguments.index("--entry")
        if at + 1 >= len(arguments):
            break
        entries.append(arguments[at + 1])
        del arguments[at : at + 2]
    if "--kind" in arguments:
        at = arguments.index("--kind")
        kind = arguments[at + 1] if at + 1 < len(arguments) else None
        del arguments[at : at + 2]
    if len(arguments) != 2 or kind not in ("log", "probe-log"):
        print(
            "usage: entry-blocks.py docs/DECISIONS.md <log> --kind log|probe-log [--entry N ...] (the kind is required)"
        )
        sys.exit(2)
    for entry in entries:
        if not re.fullmatch(r"\d+", entry):
            print("entry-blocks: --entry takes an entry number, not " + repr(entry))
            sys.exit(2)
    return arguments[0], arguments[1], kind, entries


def entries_in(text: str) -> dict:
    starts = [(m.start(), int(m.group(1))) for m in re.finditer(r"(?m)^## (\d+)\.", text)]
    found = {}
    for position, (start, number) in enumerate(starts):
        end = starts[position + 1][0] if position + 1 < len(starts) else len(text)
        found[number] = text[start:end]
    return found


def check(entry: str, number: int, kind: str, log_lines: list) -> int:
    """Print one line for this entry and return how many block lines were missing."""
    # The kind is the opening fence's info string: bare or `log` for the fixture job, `probe-log` for the
    # probe job. Any other tag is an error rather than a block nobody checks.
    blocks = []
    other = 0
    lines = entry.splitlines()
    index = 0
    while index < len(lines):
        stripped = lines[index].lstrip()
        if stripped.startswith("```"):
            info = stripped[3:].strip()
            if info not in ("", "log", "probe-log"):
                print(
                    "entry-blocks: entry {} has a fence this guard does not understand: {!r}".format(
                        number, info
                    )
                )
                sys.exit(1)
            fence_kind = "probe-log" if info == "probe-log" else "log"
            body = []
            cursor = index + 1
            while cursor < len(lines) and not lines[cursor].lstrip().startswith("```"):
                body.append(lines[cursor])
                cursor += 1
            if fence_kind == kind:
                blocks.append((index + 1, "\n".join(body)))
            else:
                other += 1
            index = cursor + 1
        else:
            index += 1

    # Each non-empty line of a block has to appear in the log as a whole line, in the block's order. Whole
    # lines rather than the block as one string, because a block may gather lines from rows that are not
    # adjacent in the log; and whole lines rather than substrings, because an abridged line is a substring of
    # the printed one and a substring test would pass it.
    positions = {}
    for position, line in enumerate(log_lines):
        positions.setdefault(line, []).append(position)
    missing = 0
    for line_number, block in blocks:
        if not block.strip():
            continue
        cursor = 0
        block_lines = [line for line in block.splitlines() if line.strip()]
        for offset, line in enumerate(block_lines):
            hits = [p for p in positions.get(line, []) if p >= cursor]
            if not hits:
                missing += 1
                print(
                    "entry block line not in the log: entry {} of docs/DECISIONS.md, block at line {}, its line {}: {}".format(
                        number, line_number, offset + 1, line[:120]
                    )
                )
                break
            cursor = hits[0] + 1
    print(
        "entry blocks checked in entry {}: {} ({}), blocks with a line missing from the log: {}, blocks of the other kind: {}".format(
            number, len(blocks), kind, missing, other
        )
    )
    return missing


def main() -> int:
    decisions_path, log_path, kind, wanted = parse_arguments()
    text = open(decisions_path, encoding="utf-8").read()
    found = entries_in(text)
    if not found:
        print("entry-blocks: no entry heading found in " + decisions_path)
        return 1
    if not wanted:
        wanted = [str(max(found))]
    log_lines = open(log_path, encoding="utf-8", errors="replace").read().splitlines()
    missing = 0
    for entry in wanted:
        number = int(entry)
        if number not in found:
            print("entry-blocks: " + decisions_path + " has no entry " + entry)
            return 1
        missing += check(found[number], number, kind, log_lines)
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
