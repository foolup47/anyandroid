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

A fence can also quote a line this tree no longer prints, because a later bundle changed the behaviour the line
described: entries 102 and 103 quote the widened shim row's `getenv` check and its `checks: 26 of 26 passed`, and entry
473 renamed that check and made the row print 27 (docs/DECISIONS.md entry 474). A log line is not a permanent
interface, so a check that demands every old quote still appear in a fresh log fails whenever behaviour changes, which
is the opposite of what it is for: it is for catching a quote that was never true. `scripts/entry-block-exceptions.txt`
declares those, one line per exception, with the entry, the kind, the quoted line and why. An exception excuses one
line of one entry and nothing else - the rest of the block is still checked - and every declaration is itself checked:
the entry has to exist, the ceiling in the file has to allow it, the entry's fences of that kind have to carry the
line, and the log this run produced must not print it. The last rule is what keeps the file from becoming a way to
silence a quote that is fine, and the row prints the exceptions it applied so a reader sees what was excused.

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
    exceptions = None
    while "--exceptions" in arguments:
        at = arguments.index("--exceptions")
        if at + 1 >= len(arguments):
            break
        exceptions = arguments[at + 1]
        del arguments[at : at + 2]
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
            "[--exceptions PATH] (the kind is required)"
        )
        sys.exit(2)
    for entry in entries:
        if not re.fullmatch(r"\d+", entry):
            print("entry-blocks: --entry takes an entry number, not " + repr(entry))
            sys.exit(2)
    if exceptions is None:
        exceptions = os.path.join(os.path.dirname(os.path.abspath(__file__)), "entry-block-exceptions.txt")
    return arguments[0], arguments[1], kind, entries, not os.environ.get("CI"), exceptions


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


EXCEPTION_KINDS = ("log", "probe-log", "probe-guard")


def read_exceptions(path: str, found: dict, log_lines: list, kind: str) -> tuple:
    """(by_entry, declared_here, other_kind, defects, ceiling) read from scripts/entry-block-exceptions.txt.

    `by_entry` maps an entry number to the lines this file excuses in it, so a check can skip those and check the rest.
    Everything else is a count the row prints, and `defects` is what makes the file itself checkable: a declaration
    that excuses nothing, or excuses a line the log does print, is a way to silence a quote that is fine.
    """
    by_entry = {}
    declared_here = 0
    other_kind = 0
    defects = 0
    try:
        text = open(path, encoding="utf-8").read()
    except OSError:
        print(
            "entry block exceptions: {} cannot be read, so no fence is excused and the declarations cannot be "
            "checked".format(path)
        )
        return {}, 0, 0, 1, None
    lines = text.splitlines()
    # The ceiling first, in its own pass: every rule below is about an entry number, and none of them means anything
    # until the file has said which entries it may name.
    ceiling = None
    ceiling_lines = [line for line in lines if "\t" not in line and line.split()[:1] == ["ceiling"]]
    if len(ceiling_lines) != 1:
        print(
            "entry block exceptions: {} declares {} ceiling lines, and it needs exactly one: 'ceiling <entry "
            "number>'".format(path, len(ceiling_lines))
        )
        defects += 1
    if len(ceiling_lines) == 1:
        fields = ceiling_lines[0].split()
        if len(fields) != 2 or not re.fullmatch(r"\d+", fields[1]):
            print(
                "entry block exceptions: {}: the ceiling line reads 'ceiling <entry number>', not {}".format(
                    path, repr(ceiling_lines[0])
                )
            )
            defects += 1
        else:
            ceiling = int(fields[1])
    if ceiling is not None and ceiling not in found:
        print("entry block exceptions: {}: the ceiling of {} is not an entry in docs/DECISIONS.md".format(path, ceiling))
        defects += 1
    present = set(log_lines)
    for number, line in enumerate(lines, 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if "\t" not in line and line.split()[:1] == ["ceiling"]:
            continue
        fields = line.split("\t")
        if len(fields) != 4:
            print(
                "entry block exceptions: {} line {}: an exception is four tab-separated fields - the entry, the kind, "
                "the quoted line and why - and this line has {}".format(path, number, len(fields))
            )
            defects += 1
            continue
        entry_field, exception_kind, quoted, reason = fields
        entry_field = entry_field.strip()
        exception_kind = exception_kind.strip()
        reason = reason.strip()
        if not re.fullmatch(r"\d+", entry_field):
            print(
                "entry block exceptions: {} line {}: the first field is an entry number, not {}".format(
                    path, number, repr(entry_field)
                )
            )
            defects += 1
            continue
        entry_number = int(entry_field)
        if entry_number not in found:
            print(
                "entry block exceptions: {} line {}: docs/DECISIONS.md has no entry {}, so this exception names "
                "nothing".format(path, number, entry_number)
            )
            defects += 1
            continue
        if ceiling is not None and entry_number > ceiling:
            print(
                "entry block exceptions: {} line {}: entry {} is above this file's ceiling of {}, so a quote a later "
                "bundle changes in a newer entry is fixed in that entry rather than excused here".format(
                    path, number, entry_number, ceiling
                )
            )
            defects += 1
            continue
        if exception_kind not in EXCEPTION_KINDS:
            print(
                "entry block exceptions: {} line {}: the kind is {!r}, and this file excuses lines checked against a "
                "log - one of {} - because a record quote is checked against the record".format(
                    path, number, exception_kind, ", ".join(EXCEPTION_KINDS)
                )
            )
            defects += 1
            continue
        if not reason:
            print(
                "entry block exceptions: {} line {}: the exception for entry {} carries no reason, and a line with no "
                "reason is a quote somebody stopped defending".format(path, number, entry_number)
            )
            defects += 1
            continue
        if exception_kind != kind:
            other_kind += 1
            continue
        carried = set()
        for _, info, body in blocks_in(found[entry_number], entry_number):
            if kind_of(info) == kind:
                carried.update(text_line for text_line in body if text_line.strip())
        if quoted not in carried:
            print(
                "entry block exceptions: {} line {}: no {} fence in entry {} carries the line this exception names, "
                "so it would excuse nothing: {}".format(path, number, kind, entry_number, quoted[:120])
            )
            defects += 1
            continue
        if quoted in present:
            print(
                "entry block exceptions: {} line {}: the log this run produced prints the line entry {} is excused, "
                "so the exception is not needed and would silence a quote that is fine: {}".format(
                    path, number, entry_number, quoted[:120]
                )
            )
            defects += 1
            continue
        declared_here += 1
        by_entry.setdefault(entry_number, {})[quoted] = reason
    for entry_number, excused in sorted(by_entry.items()):
        for quoted, reason in excused.items():
            print("entry block exception: entry {}, excused: {} ({})".format(entry_number, quoted, reason))
    return by_entry, declared_here, other_kind, defects, ceiling


def check_log(entry: str, number: int, kind: str, log_lines: list, excepted: dict = None) -> tuple:
    """(lines missing from the log, lines excused) for this entry, and one printed line per entry."""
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
    excused = 0
    for line_number, body in blocks:
        if not "\n".join(body).strip():
            continue
        cursor = 0
        block_lines = [line for line in body if line.strip()]
        for offset, line in enumerate(block_lines):
            if excepted and line in excepted:
                excused += 1
                continue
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
    if excused:
        print(
            "entry block exceptions applied in entry {}: {}, each a line a later bundle changed the behaviour of".format(
                number, excused
            )
        )
    return missing, excused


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
    decisions_path, log_path, kind, wanted, allow_missing, exceptions_path = parse_arguments()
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

    # The declared exceptions, read before anything is checked so a declaration that excuses nothing is refused here
    # rather than passing as a green run. `defects` is added to the exit status: an exception file that does not hold
    # what it says is a hole in this guard, whatever the fences do.
    excepted, declared_here, other_kind, defects, ceiling = read_exceptions(
        exceptions_path, found, log_lines, kind
    )

    missing = 0
    skipped = 0
    checked = 0
    applied = 0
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
            miss, excused = check_log(entry, int(number), kind, log_lines, excepted.get(int(number)))
            missing += miss
            applied += excused
    if kind == "record":
        print(
            "record quotes: {} checked, {} with a line not in the record, {} not checked here".format(
                checked, missing, skipped
            )
        )
    print(
        "entry block exceptions: {} declared in {}, {} applied by the entries this run checked, {} not reached by "
        "them, {} for another kind, {} refused, ceiling {}".format(
            declared_here,
            exceptions_path,
            applied,
            declared_here - applied,
            other_kind,
            defects,
            ceiling if ceiling is not None else "none",
        )
    )
    return 1 if missing or defects else 0


if __name__ == "__main__":
    sys.exit(main())
