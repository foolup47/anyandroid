#!/usr/bin/env python3
"""Every fenced block in the newest entry of docs/DECISIONS.md has to appear in the log it came from.

    scripts/entry-blocks.py docs/DECISIONS.md /path/to/a/log --kind log|probe-log

Two kinds, because two jobs print the lines the entries quote. A fence written bare (or with the info string
`log`) is checked against the fixture job's log, which is where every block written before entry 104 came from.
A fence whose info string is `probe-log` is checked against the probe job's log, which is where the lines a
Windows host prints live. `--kind` is required and has no default: a job that forgets it fails instead of
silently checking the other job's log. Only blocks of the requested kind are checked, and the line this prints
names the kind and counts the blocks it did not check, so one job's line still shows the whole picture.

Why: four entries quoted a block that was shorter than the number beside it (entries 84, 86, 93 and 97), and
each time the block read as verbatim while being abridged. The check is mechanical now: a block that is not
in the log, somewhere, fails, and the failure names the line the block starts on and its first line. A block
that legitimately comes from an earlier row still passes, because the whole log is searched, not the region
around one row.
"""

import re
import sys


def main() -> int:
    arguments = sys.argv[1:]
    kind = None
    if "--kind" in arguments:
        at = arguments.index("--kind")
        kind = arguments[at + 1] if at + 1 < len(arguments) else None
        del arguments[at : at + 2]
    if len(arguments) != 2 or kind not in ("log", "probe-log"):
        print(
            "usage: entry-blocks.py docs/DECISIONS.md <log> --kind log|probe-log (the kind is required)"
        )
        return 2
    decisions_path, log_path = arguments[0], arguments[1]
    text = open(decisions_path, encoding="utf-8").read()
    starts = [m.start() for m in re.finditer(r"(?m)^## \d+\.", text)]
    if not starts:
        print("entry-blocks: no entry heading found in " + decisions_path)
        return 1
    entry = text[starts[-1] :]
    entry_number = re.match(r"## (\d+)\.", entry).group(1)
    log = open(log_path, encoding="utf-8", errors="replace").read()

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
                        entry_number, info
                    )
                )
                return 1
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
    log_lines = log.splitlines()
    log_positions = {}
    for position, line in enumerate(log_lines):
        log_positions.setdefault(line, []).append(position)
    missing = 0
    for line_number, block in blocks:
        if not block.strip():
            continue
        cursor = 0
        block_lines = [line for line in block.splitlines() if line.strip()]
        for offset, line in enumerate(block_lines):
            positions = [p for p in log_positions.get(line, []) if p >= cursor]
            if not positions:
                missing += 1
                print(
                    "entry block line not in the log: entry {} of {}, block at line {}, its line {}: {}".format(
                        entry_number,
                        decisions_path,
                        line_number,
                        offset + 1,
                        line[:120],
                    )
                )
                break
            cursor = positions[0] + 1
    print(
        "entry blocks checked in entry {}: {} ({}), blocks with a line missing from the log: {}, blocks of the other kind: {}".format(
            entry_number, len(blocks), kind, missing, other
        )
    )
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
