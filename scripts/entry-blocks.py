#!/usr/bin/env python3
"""Every fenced block in an entry of docs/DECISIONS.md has to appear in the evidence its fence names.

    scripts/entry-blocks.py docs/DECISIONS.md /path/to/a/log --kind log|probe-log|record [--entry N ...]
                            [--allow-missing-repo]

Four kinds, because four things print the lines the entries quote. A fence written bare (or with the info
string `log`) is checked against the fixture job's log, which is where every block written before entry 104
came from. A fence whose info string is `probe-log` is checked against the probe job's log, which is where the
lines a Windows host prints live. A fence whose info string is `probe-guard` is checked against the probe-guard
job's log, which is where the rows that need the probe's artifacts run - entries 282, 283 and 285 quoted rows
that job runs and the fixture job does not, and they were tagged for the wrong log until entry 311. `--kind` is required and has no default: a job that forgets it fails instead
of silently checking the other job's log. Only blocks of the requested kind are checked, and the line this
prints names the kind and counts the blocks it did not check, so one job's line still shows the whole picture.

The third kind is `record`, for a quote of this file itself: the old text a correction records, or a line a row
printed at a commit whose log has expired. A fence tagged `record <sha>` is checked against
`git show <sha>:docs/DECISIONS.md` and a sha that does not resolve fails the row rather than skipping it. A
fence tagged `record` with no sha is checked against the file's own history: `git log -S<line> -- docs/DECISIONS.md`
must name a commit, so the text was in the record at some point. The sha form is the stronger one and the one to
use when the commit is known; the bare form exists because the repository is private to the machine that pushes
it, so a sha typed here would be a value from memory, which is the class of error this record keeps fixing.

The rule the tags follow, in one sentence: a `log` fence may only quote text that is the same on every host and every
run, and anything carrying a version, a count, a path, an address or a timing is `record`, with the run it came from
named beside it (docs/DECISIONS.md entry 313).

A tree with no repository cannot answer either form, and the two callers disagree about what that means, so the
row decides from the environment rather than from a flag, which keeps the command identical in both places and
therefore comparable by scripts/row-parity.py: on a machine that is not CI it prints how many record quotes it did
not check and why, so "skipped" is visible rather than implied by silence, and in CI a missing repository or a sha
that does not resolve fails the row.

Why any of this exists: four entries quoted a block that was shorter than the number beside it (entries 84, 86,
93 and 97), and each time the block read as verbatim while being abridged. The check is mechanical now: a block
that is not in its evidence, somewhere, fails, and the failure names the line the block starts on and its first
line. A block that legitimately comes from an earlier row still passes, because the whole log is searched, not
the region around one row.
"""

import os
import re
import bisect
import functools
import subprocess
import sys


def parse_arguments() -> tuple:
    arguments = sys.argv[1:]
    kind = None
    entries = []
    allow_missing_repo = False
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
    if len(arguments) != 2 or kind not in ("log", "probe-log", "probe-guard", "record"):
        print(
            "usage: entry-blocks.py docs/DECISIONS.md <log> --kind log|probe-log|probe-guard|record [--entry N ...] "
            "(the kind is required)"
        )
        sys.exit(2)
    for entry in entries:
        if not re.fullmatch(r"\d+", entry):
            print("entry-blocks: --entry takes an entry number, not " + repr(entry))
            sys.exit(2)
    return arguments[0], arguments[1], kind, entries, not os.environ.get("CI")


def entries_in(text: str) -> dict:
    starts = [(m.start(), int(m.group(1))) for m in re.finditer(r"(?m)^## (\d+)\.", text)]
    found = {}
    for position, (start, number) in enumerate(starts):
        end = starts[position + 1][0] if position + 1 < len(starts) else len(text)
        found[number] = text[start:end]
    return found


@functools.lru_cache(maxsize=None)
def blocks_in(entry: str, number: int) -> tuple:
    """(line number, info string, body) for every fence in this entry, parsed once per entry."""
    blocks = []
    lines = entry.splitlines()
    index = 0
    while index < len(lines):
        stripped = lines[index].lstrip()
        if stripped.startswith("```"):
            info = stripped[3:].strip()
            if info not in ("", "log", "probe-log", "probe-guard", "record") and not info.startswith("record "):
                print("entry-blocks: entry {} has a fence this guard does not understand: {!r}".format(number, info))
                sys.exit(1)
            body = []
            cursor = index + 1
            while cursor < len(lines) and not lines[cursor].lstrip().startswith("```"):
                body.append(lines[cursor])
                cursor += 1
            blocks.append((index + 1, info, body))
            index = cursor + 1
        else:
            index += 1
    return tuple(blocks)


def kind_of(info: str) -> str:
    if info in ("", "log"):
        return "log"
    if info == "probe-log":
        return "probe-log"
    if info == "probe-guard":
        return "probe-guard"
    return "record"


def check_log(entry: str, number: int, kind: str, log_lines: list) -> int:
    """Print one line for this entry and return how many block lines were missing."""
    blocks = [(line, body) for line, info, body in blocks_in(entry, number) if kind_of(info) == kind]
    other = sum(1 for _, info, _ in blocks_in(entry, number) if kind_of(info) != kind)

    # Each non-empty line of a block has to appear in the log as a whole line, in the block's order. Whole
    # lines rather than the block as one string, because a block may gather lines from rows that are not
    # adjacent in the log; and whole lines rather than substrings, because an abridged line is a substring of
    # the printed one and a substring test would pass it.
    positions = {}
    for position, line in enumerate(log_lines):
        positions.setdefault(line, []).append(position)
    missing = 0
    for line_number, body in blocks:
        if not "\n".join(body).strip():
            continue
        cursor = 0
        block_lines = [line for line in body if line.strip()]
        for offset, line in enumerate(block_lines):
            # Bisect rather than a scan: a line that appears thousands of times made this quadratic, and the row spent
            # minutes of CPU instead of printing a verdict, which cost two whole gate runs before it was measured
            # (docs/DECISIONS.md entry 441).
            found = positions.get(line, [])
            at = bisect.bisect_left(found, cursor)
            hits = found[at:]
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


def git(root: str, arguments: list):
    """(returncode, stdout) for a git command run in the tree that holds docs/DECISIONS.md."""
    completed = subprocess.run(["git", "-C", root] + arguments, capture_output=True, text=True)
    return completed.returncode, completed.stdout


def check_record(entry: str, number: int, root: str, repo: bool, allow_missing: bool) -> tuple:
    """(blocks checked, missing, skipped) for the record quotes in this entry."""
    record_blocks = [(line, info, body) for line, info, body in blocks_in(entry, number) if kind_of(info) == "record"]
    if not record_blocks:
        return 0, 0, 0
    if not repo:
        if not allow_missing:
            print(
                "entry-blocks: entry {} carries {} record quote(s) and this tree has no repository to check them "
                "against".format(number, len(record_blocks))
            )
            sys.exit(1)
        print("record quotes in entry {}: {}, not checked: no repository in this tree".format(number, len(record_blocks)))
        return 0, 0, len(record_blocks)

    missing = 0
    for line_number, info, body in record_blocks:
        sha = info[len("record") :].strip()
        if sha:
            code, text = git(root, ["show", "{}:docs/DECISIONS.md".format(sha)])
            if code != 0:
                print(
                    "record quote: entry {} of docs/DECISIONS.md, block at line {}: the sha {} does not resolve in "
                    "this repository".format(number, line_number, sha)
                )
                missing += 1
                continue
            present = set(text.splitlines())
            for offset, line in enumerate([l for l in body if l.strip()]):
                if line not in present:
                    missing += 1
                    print(
                        "record quote: entry {} of docs/DECISIONS.md, block at line {}, its line {}: not in "
                        "docs/DECISIONS.md at {}".format(number, line_number, offset + 1, sha)
                    )
                    break
        else:
            for offset, line in enumerate([l for l in body if l.strip()]):
                code, text = git(root, ["log", "-S", line, "--format=%H", "--", "docs/DECISIONS.md"])
                if code != 0 or not text.strip():
                    missing += 1
                    print(
                        "record quote: entry {} of docs/DECISIONS.md, block at line {}, its line {}: no commit in this "
                        "repository has it".format(number, line_number, offset + 1)
                    )
                    break
    print(
        "record quotes checked in entry {}: {}, blocks with a line not in the record: {}".format(
            number, len(record_blocks), missing
        )
    )
    return len(record_blocks), missing, 0


def main() -> int:
    decisions_path, log_path, kind, wanted, allow_missing = parse_arguments()
    text = open(decisions_path, encoding="utf-8").read()
    found = entries_in(text)
    if not found:
        print("entry-blocks: no entry heading found in " + decisions_path)
        return 1
    if not wanted:
        wanted = [str(max(found))]

    root = os.path.dirname(os.path.dirname(os.path.abspath(decisions_path)))
    repo = git(root, ["rev-parse", "--git-dir"])[0] == 0

    log_lines = []
    if kind != "record":
        log_lines = open(log_path, encoding="utf-8", errors="replace").read().splitlines()

    missing = 0
    skipped = 0
    checked = 0
    for number in wanted:
        entry = found.get(int(number))
        if entry is None:
            print("entry-blocks: no entry {} in docs/DECISIONS.md".format(number))
            return 1
        if kind == "record":
            blocks, miss, skip = check_record(entry, int(number), root, repo, allow_missing)
            checked += blocks
            missing += miss
            skipped += skip
        else:
            missing += check_log(entry, int(number), kind, log_lines)
    if kind == "record":
        print(
            "record quotes: {} checked, {} with a line not in the record, {} not checked here".format(
                checked, missing, skipped
            )
        )
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
