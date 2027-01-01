#!/usr/bin/env python3
"""Write the lines a set of entries quote, as the log those quotes need.

    scripts/entry-blocks-synthetic-log.py docs/DECISIONS.md --kind log --entry 93 --entry 510

The block guard's second check - a list that carries blocks of the requested kind must pass - used to run against the
CI job's own log, so it passed or failed on which rows the host happened to run rather than on the guard. On Windows
the log does not carry the lines entries 93 and 510 quote, and the row failed there for that reason alone: the first
Windows gate run in ten days found it (docs/DECISIONS.md entry 704).

So the log is built here, from the blocks themselves, and the check is the guard's rather than the runner's. What this
writes is every line of every fenced block of the requested kind in the entries named, in order, with the fence markers
left out. Two things make it a measurement rather than a tautology: it refuses to write an empty log, and it reports,
per entry, how many lines it took, so the row can require that each entry it named actually contributed.
"""

import argparse
import re
import sys

FENCE = re.compile(r"^```(.*)$")
HEADING = re.compile(r"^## (\d+)\.")


def blocks(text: str, numbers: list, kind: str) -> tuple:
    """(lines, per-entry counts) for the fenced blocks of `kind` in the entries named.

    Every fence line toggles: a fence inside a block closes it whatever its info string says, and the info string of the
    fence that opens one decides whether its lines are taken. Reading a closing fence as an opening one is how the first
    version of this helper took 74 lines from an entry whose blocks hold 8, and then passed them to a check that could
    not find them (docs/DECISIONS.md entry 704).
    """
    lines, counts = [], {number: 0 for number in numbers}
    current, inside_any, collect = None, False, False
    for line in text.splitlines():
        heading = HEADING.match(line)
        if heading:
            current = int(heading.group(1))
            inside_any, collect = False, False
            continue
        fence = FENCE.match(line)
        if fence:
            if inside_any:
                inside_any, collect = False, False
            else:
                inside_any = True
                info = fence.group(1).strip()
                fence_kind = info.split()[0] if info else "log"
                collect = current in counts and fence_kind == kind
            continue
        if collect and current in counts:
            lines.append(line)
            counts[current] += 1
    return lines, counts


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("document")
    parser.add_argument("--kind", required=True)
    parser.add_argument("--entry", type=int, action="append", required=True)
    arguments = parser.parse_args()
    with open(arguments.document, encoding="utf-8") as handle:
        text = handle.read()
    lines, counts = blocks(text, arguments.entry, arguments.kind)
    empty = [str(number) for number, count in counts.items() if count == 0]
    if empty:
        print(
            "synthetic log: entry {} carries no block of kind {}, so the log this row builds would not contain what it "
            "claims".format(", ".join(empty), arguments.kind),
            file=sys.stderr,
        )
        return 1
    if not lines:
        print("synthetic log: no line was taken from any block, so the log is empty", file=sys.stderr)
        return 1
    for number in arguments.entry:
        print(
            "synthetic log: entry {} contributed {} line(s) of kind {}".format(number, counts[number], arguments.kind),
            file=sys.stderr,
        )
    # The marker is the first line so the attribution rule can scope its exception to this file rather than to any file
    # that happens to lack row headers (docs/DECISIONS.md entry 915).
    marker = "entry blocks guard: this log was built from the blocks of the entries named, not by a gate run"
    sys.stdout.write(marker + "\n" + "\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
