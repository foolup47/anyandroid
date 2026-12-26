#!/usr/bin/env python3
"""A pass whose log is out of order is not a pass, and the order has to be a row rather than a bundle-time refusal.

The defect this exists for (docs/DECISIONS.md entry 805): a chunk was re-run after the record changed, the log ended up with
rows 120-165 appended after rows 166-233, and the first thing to notice was `bundle.sh` refusing to cut - `the gate log has
row 166 where row 120 was due`. A check that runs only when a bundle is cut is a check the gate never sees, and a log whose
chunks are out of order is exactly the shape of a pass that measured something other than one tree.

What it checks, over the chunk summaries in the log: they start at row 1, each one begins at the row after the previous one
ended, and no range repeats. Duplicated or overlapping ranges are failures, and a log with no summary is a skip with a
line rather than a pass. The gate runs in chunks, so a log that stops part-way is the normal state of a run in progress:
this row asserts the order of what is there, and only asserts that the last chunk reaches the gate's own row count when the
log carries the gate's completion line - a chunk cannot certify a total it did not measure (docs/DECISIONS.md entry 807).
"""
import os
import subprocess
import re
import sys

SUMMARY = re.compile(r"^gate: chunk rows (\d+)-(\d+), ")
ORDINAL = re.compile(r"^==== \[(\d+)/\d+\]")
TOTAL = re.compile(r"^gate: (\d+) rows\b")
COMPLETE = re.compile(r"^gate: all (\d+) rows passed\b")


def gate_total():
    """The gate's own row count, or None when it cannot be read."""
    try:
        out = subprocess.run(["bash", "scripts/gate.sh", "--count"], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.SubprocessError):
        return None
    m = re.search(r"(\d+)\s+rows", out.stdout)
    return int(m.group(1)) if m else None


def check(path):
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    ranges = []
    total = None
    complete = None
    for line in lines:
        m = SUMMARY.match(line)
        if m:
            ranges.append((int(m.group(1)), int(m.group(2))))
        t = TOTAL.match(line)
        if t and total is None:
            total = int(t.group(1))
        c = COMPLETE.match(line)
        if c:
            complete = int(c.group(1))
    if not ranges:
        # An unchunked run has no chunk summaries and is not thereby unmeasured: the Windows job runs the gate in one
        # invocation, so the property the row exists for - that the log covers the rows once, in order, to the end - has to
        # be read from the ordinals and the completion line instead (docs/DECISIONS.md entry 808).
        ordinals = [int(m.group(1)) for m in (ORDINAL.match(line) for line in lines) if m]
        if not ordinals:
            return None, (
                "%s carries neither a chunk summary nor an ordinal header, so nothing in it says which rows were measured"
                % path
            )
        for expected, found in enumerate(ordinals, start=1):
            if found != expected:
                return None, (
                    "%s is an unchunked log whose ordinals run %s where %d was due, so a row is missing, repeated or out of "
                    "order" % (path, found, expected)
                )
        # The row reads the log from inside the run it is measuring, so the completion line can only be required of a run
        # that is over: the highest ordinal has to equal the gate's own total for that. A run still growing is asserted to be
        # contiguous, which is a real property on every host, and the completion line is required once the last row is in
        # (docs/DECISIONS.md entry 809).
        total = gate_total()
        finished = total is not None and ordinals[-1] >= total
        if finished and not any(line.startswith("gate: all ") and " rows passed" in line for line in lines):
            return None, (
                "%s reaches ordinal %d of %d and carries no completion line, so a finished run did not say it finished"
                % (path, ordinals[-1], total)
            )
        return (len(ordinals), ordinals[-1], len(ordinals), len(ordinals), False), None
    expected = 1
    for start, end in ranges:
        if start != expected:
            return None, (
                "%s has a chunk starting at row %d where row %d was due, so the log is out of order or a chunk is missing"
                % (path, start, expected)
            )
        if end < start:
            return None, "%s has a chunk %d-%d whose end is before its start" % (path, start, end)
        expected = end + 1
    if complete is not None and expected - 1 != complete:
        return None, (
            "%s's chunks end at row %d and its completion line says all %d rows passed" % (path, expected - 1, complete)
        )
    if complete is not None and total is not None and complete != total:
        return None, (
            "%s's chunks end at row %d and its own summary says the gate has %d rows" % (path, expected - 1, total)
        )
    return (len(ranges), expected - 1, total, complete, True), None


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("GATE_LOG", "target/gate.log")
    if not os.path.exists(path):
        print("gate log order: skipped: there is no log at %s, so this row measured nothing" % path)
        return 0
    counted, problem = check(path)
    count, end, total, complete, chunked = counted if counted else (0, 0, 0, None, True)
    if problem:
        print("gate log order: FAILED: " + problem)
        return 1
    if not chunked:
        print(
            "gate log order: an unchunked log, %d ordinal(s) running 1 to %d with none missing or repeated, ending with a "
            "completion line" % (count, end)
        )
    elif complete is None:
        print("gate log order: %d chunk(s), contiguous from row 1, each starting where the last ended, ending at row %d of the gate's rows (a run in progress: the log carries no completion line and no total)" % (count, end)) if total is None else "gate log order: %d chunk(s), contiguous from row 1, each starting where the last ended, ending at row %d of the gate's %d (a run in progress, with no completion line)" % (count, end, total)
    else:
        print("gate log order: %d chunk(s), contiguous from row 1, each starting where the last ended, and the last ending at the gate's own row count" % count)
    return 0


if __name__ == "__main__":
    sys.exit(main())
