#!/usr/bin/env python3
"""Every chunk summary has a marker above it, every marker names a tree, and every marker names the same tree.

The defect: the markers were written by whoever drove the chunks, outside the gate, so a chunk that began at row 1 had its
marker destroyed by the gate truncating the log, and one chunk had no tree in its marker at all. Nothing read them either,
so a log that could not say which tree a chunk ran at looked the same as one that could (docs/DECISIONS.md entry 799).

usage: row-gate-markers.py [log]   (default: $GATE_LOG or target/gate.log)
"""
import os
import re
import sys

MARKER = re.compile(r"^pass: run (\d+) starting chunk (\S+) at tree ([0-9a-f]{16})$")
SUMMARY = re.compile(r"^gate: chunk rows ")
LOOSE = re.compile(r"^pass: run ")


def check(path):
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    failures = 0
    trees = set()
    last_marker = None
    markers = 0
    for number, line in enumerate(lines, 1):
        if LOOSE.match(line):
            m = MARKER.match(line)
            if not m:
                print("gate markers: FAILED: %s:%d is a marker without a tree or malformed: %s" % (path, number, line[:100]))
                failures += 1
                continue
            markers += 1
            trees.add(m.group(3))
            last_marker = number
        elif SUMMARY.match(line):
            if last_marker is None:
                print("gate markers: FAILED: %s:%d is a chunk summary with no marker above it: %s" % (path, number, line[:90]))
                failures += 1
            else:
                last_marker = None
    if markers == 0:
        print("gate markers: FAILED: %s carries no `pass: run` marker, so no chunk in it says which tree it ran at" % path)
        failures += 1
    if len(trees) > 1:
        print("gate markers: FAILED: %s's markers name %d different trees: %s" % (path, len(trees), ", ".join(sorted(trees))))
        failures += 1
    return failures, markers, trees


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("GATE_LOG", "target/gate.log")
    if not os.path.exists(path):
        print("gate markers: skipped: there is no log at %s, so this row measured nothing" % path)
        return 0
    failures, markers, trees = check(path)
    if failures:
        print("gate markers: %d problem(s) across %d marker(s)" % (failures, markers))
        return 1
    print("gate markers: %d marker(s), each naming a tree, one tree in all of them (%s), and every chunk summary has one above it"
          % (markers, ", ".join(sorted(trees))))
    return 0


if __name__ == "__main__":
    sys.exit(main())
