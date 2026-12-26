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
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bash_interp import bash_interpreter  # noqa: E402

SUMMARY = re.compile(r"^gate: chunk rows (\d+)-(\d+), ")
ORDINAL = re.compile(r"^==== \[(\d+)/(\d+)\]")
TOTAL = re.compile(r"^gate: (\d+) rows\b")
COMPLETE = re.compile(r"^gate: all (?:(\d+) )?rows passed(?: \((\d+) rows\b)?")


def gate_total():
    """The gate's own row count as `gate.sh --count` reports it, and the reason when it cannot be read.

    The interpreter comes from `bash_interp`, not from a bare `bash`: the first version of this function ran PATH's bash,
    which on the Windows runner is the WSL launcher, so the count came back empty and the row silently stopped requiring a
    completion line on the only host the branch exists for (docs/DECISIONS.md entry 809).
    """
    try:
        out = subprocess.run(
            [bash_interpreter("gate log order"), "scripts/gate.sh", "--count"], capture_output=True, text=True, timeout=60
        )
    except (OSError, subprocess.SubprocessError) as error:
        return None, "gate.sh --count could not be started: %s" % error
    if out.returncode != 0:
        return None, "gate.sh --count exited %d; stdout %r; stderr %r" % (
            out.returncode, out.stdout.strip()[:200], out.stderr.strip()[:200]
        )
    m = re.search(r"(\d+)\s+rows", out.stdout)
    if not m:
        return None, "gate.sh --count printed no row count: %r" % out.stdout.strip()[:200]
    return int(m.group(1)), None


def check(path):
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    ranges = []
    total = None
    complete = None
    for line in lines:
        if line.startswith("gate: all ") and " rows passed" in line:
            c = COMPLETE.match(line)
            if not (c and (c.group(1) or c.group(2))):
                return None, (
                    "%s carries a completion line that does not say how many rows passed: %r, so nothing in it can be checked "
                    "against the rows the log measured" % (path, line[:120])
                )
        m = SUMMARY.match(line)
        if m:
            ranges.append((int(m.group(1)), int(m.group(2))))
        t = TOTAL.match(line)
        if t and total is None:
            total = int(t.group(1))
        c = COMPLETE.match(line)
        if c and (c.group(1) or c.group(2)):
            complete = int(c.group(1) or c.group(2))
    if not ranges:
        # An unchunked run has no chunk summaries and is not thereby unmeasured: the Windows job runs the gate in one
        # invocation, so the property the row exists for - that the log covers the rows once, in order, to the end - has to
        # be read from the ordinals and the completion line instead (docs/DECISIONS.md entry 808).
        headers = [m for m in (ORDINAL.match(line) for line in lines) if m]
        ordinals = [int(m.group(1)) for m in headers]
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
        # The total comes from the log's own ordinal headers - `[110/218]` says this run was measuring a gate of 218 rows -
        # and `gate.sh --count` only confirms that the log belongs to the gate that is running. Reading the total from the
        # script instead was wrong twice over: it compares a 200-row log against today's 218, which never reaches it and so
        # reads as still growing for ever, and on Windows it could not be read at all (docs/DECISIONS.md entry 809).
        declared = {int(m.group(2)) for m in headers}
        if len(declared) != 1:
            return None, (
                "%s is an unchunked log whose ordinal headers disagree about the gate's size: %s, so it is not one run of one "
                "gate" % (path, sorted(declared))
            )
        declared = declared.pop()
        counted, why = gate_total()
        if counted is None:
            return None, (
                "%s's headers say the gate has %d rows, and the row cannot read the gate's own count to confirm the log "
                "belongs to it: %s" % (path, declared, why)
            )
        if counted != declared:
            return None, (
                "%s's ordinal headers say the gate has %d rows and `gate.sh --count` says %d, so this log measured a "
                "different gate than the one running now" % (path, declared, counted)
            )
        # The row reads the log from inside the run it is measuring, so the completion line can only be required of a run
        # that is over: the highest ordinal has to reach the total the log itself declares. A run still growing is asserted
        # to be contiguous, which is a real property on every host, and the completion line is required once the last row
        # is in (docs/DECISIONS.md entry 809).
        finished = ordinals[-1] >= declared
        line = next((l for l in lines if l.startswith("gate: all ") and " rows passed" in l), None)
        if finished and line is None:
            return None, (
                "%s reaches ordinal %d of %d and carries no completion line, so a finished run did not say it finished"
                % (path, ordinals[-1], declared)
            )
        if finished:
            c = COMPLETE.match(line)
            if c and (c.group(1) or c.group(2)) and int(c.group(1) or c.group(2)) != declared:
                return None, (
                    "%s's headers say the gate has %d rows and its completion line says all %d rows passed"
                    % (path, declared, int(c.group(1) or c.group(2)))
                )
        return (len(ordinals), ordinals[-1], declared, None, False, finished), None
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
    return (len(ranges), expected - 1, total, complete, True, True), None


FIXTURES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fixtures", "gate-log-order")

# Each fixture is a log shape the row must judge, and the verdict it must produce. They are files rather than strings so a
# reader can open one and see the shape, and they carry `@COUNT@` where the gate's size goes so that adding a row to the gate
# does not turn them red for a reason that has nothing to do with this row (docs/DECISIONS.md entry 810).
SELFTEST = [
    ("growing.log", 0, "still growing"),
    ("gapped.log", 1, "where 3 was due"),
    ("finished-no-completion.log", 1, "did not say it finished"),
    ("completion-wrong-count.log", 1, "completion line says all 7 rows passed"),
    ("completion-no-count.log", 1, "does not say how many rows passed"),
    ("denominators-disagree.log", 1, "disagree about the gate's size"),
]


def self_test():
    """Run the row against each fixture and assert the verdict, or return the first disagreement as a sentence.

    Two of this row's refusals - an unreadable gate count and disagreeing denominators - cannot happen on a live run of either
    host, so without this nothing in the tree exercises them: the code would be described in the record and never run
    (docs/DECISIONS.md entry 810).
    """
    counted, why = gate_total()
    if counted is None:
        return "the fixtures cannot be built without the gate's own row count: %s" % why
    filled = "".join("==== [%d/%d] a row\nrow passed\n" % (i, counted) for i in range(1, counted + 1))
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    env = dict(os.environ, GATE_LOG_ORDER_NO_SELFTEST="1")
    for name, want_code, want_text in SELFTEST:
        source = os.path.join(FIXTURES, name)
        if not os.path.exists(source):
            return "the fixture %s is missing, so the shape it stands for is untested" % source
        text = open(source, encoding="utf-8").read().replace("@ROWS@", filled).replace("@COUNT@", str(counted))
        with tempfile.NamedTemporaryFile("w", suffix=".log", delete=False, encoding="utf-8") as handle:
            handle.write(text)
            temp = handle.name
        try:
            out = subprocess.run(
                [sys.executable, os.path.join(root, "scripts", "row-gate-log-order.py"), temp],
                capture_output=True, text=True, cwd=root, env=env, timeout=120,
            )
        finally:
            os.unlink(temp)
        said = (out.stdout + out.stderr).strip()
        if out.returncode != want_code:
            return "%s: expected exit %d, got %d: %s" % (name, want_code, out.returncode, said[:300])
        if want_text not in said:
            return "%s: the verdict does not say %r: %s" % (name, want_text, said[:300])
    return None


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("GATE_LOG", "target/gate.log")
    if not os.environ.get("GATE_LOG_ORDER_NO_SELFTEST"):
        bad = self_test()
        if bad:
            print("gate log order: FAILED: " + bad)
            return 1
    if not os.path.exists(path):
        print("gate log order: skipped: there is no log at %s, so this row measured nothing" % path)
        return 0
    counted, problem = check(path)
    count, end, total, complete, chunked, finished = counted if counted else (0, 0, 0, None, True, True)
    if problem:
        print("gate log order: FAILED: " + problem)
        return 1
    if not chunked:
        if finished:
            print(
                "gate log order: an unchunked log, %d ordinal(s) contiguous from 1 to %d with no gap and no repeat, and a "
                "completion line that says the run finished at the gate's own row count" % (count, end)
            )
        else:
            print(
                "gate log order: an unchunked log, %d ordinal(s) contiguous from 1 to %d with no gap and no repeat; the run "
                "is still growing (%d of %d rows in), so a completion line is not yet due and none was required"
                % (count, end, end, total)
            )
    elif complete is None:
        print(
            "gate log order: %d chunk(s), contiguous from row 1, each starting where the last ended, ending at row %d with "
            "no completion line: a run in progress, and no total to compare it against" % (count, end)
        )
    else:
        print(
            "gate log order: %d chunk(s), contiguous from row 1, each starting where the last ended, and the last ending at "
            "the gate's own row count" % count
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
