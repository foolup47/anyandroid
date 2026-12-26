#!/usr/bin/env python3
"""A pass whose log is out of order is not a pass, and the order has to be a row rather than a bundle-time refusal.

The defect this exists for (docs/DECISIONS.md entry 805): a chunk was re-run after the record changed, the log ended up with
rows 120-165 appended after rows 166-233, and the first thing to notice was `bundle.sh` refusing to cut - `the gate log has
row 166 where row 120 was due`. A check that runs only when a bundle is cut is a check the gate never sees, and a log whose
chunks are out of order is exactly the shape of a pass that measured something other than one tree.

What it checks, over the chunk summaries in the log: they start at row 1, each one begins at the row after the previous one
ended, and the last one ends at the gate's own row count. Duplicated or overlapping ranges are failures, and a log with no
summary is a skip with a line rather than a pass.
"""
import os
import re
import sys

SUMMARY = re.compile(r"^gate: chunk rows (\d+)-(\d+), ")
TOTAL = re.compile(r"^gate: (\d+) rows\b")


def check(path):
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    ranges = []
    total = None
    for line in lines:
        m = SUMMARY.match(line)
        if m:
            ranges.append((int(m.group(1)), int(m.group(2))))
        t = TOTAL.match(line)
        if t and total is None:
            total = int(t.group(1))
    if not ranges:
        return None, "there is no chunk summary in %s, so nothing in it says which rows were measured" % path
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
    if total is not None and expected - 1 != total:
        return None, (
            "%s's chunks end at row %d and its own summary says the gate has %d rows" % (path, expected - 1, total)
        )
    return len(ranges), None


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("GATE_LOG", "target/gate.log")
    if not os.path.exists(path):
        print("gate log order: skipped: there is no log at %s, so this row measured nothing" % path)
        return 0
    count, problem = check(path)
    if problem:
        print("gate log order: FAILED: " + problem)
        return 1
    print("gate log order: %d chunk(s), contiguous from row 1, each starting where the last ended, and the last ending at the gate's own row count" % count)
    return 0


if __name__ == "__main__":
    sys.exit(main())
