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
import collections
import functools
import subprocess
import sys
import time


def parse_arguments() -> tuple:
    arguments = sys.argv[1:]
    kind = None
    entries = []
    allow_missing_repo = "--allow-missing-repo" in arguments
    while "--allow-missing-repo" in arguments:
        arguments.remove("--allow-missing-repo")
    exceptions = None
    supersessions = None
    while "--supersessions" in arguments:
        at = arguments.index("--supersessions")
        if at + 1 >= len(arguments):
            break
        supersessions = arguments[at + 1]
        del arguments[at : at + 2]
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
            "[--exceptions PATH] [--supersessions PATH] (the kind is required)"
        )
        sys.exit(2)
    for entry in entries:
        if not re.fullmatch(r"\d+", entry):
            print("entry-blocks: --entry takes an entry number, not " + repr(entry))
            sys.exit(2)
    if exceptions is None:
        exceptions = os.path.join(os.path.dirname(os.path.abspath(__file__)), "entry-block-exceptions.txt")
    # `not os.environ.get("CI")` used to decide this, so the same tree passed on a developer's machine and failed on a
    # runner: outside CI a tree with no repository printed "not checked here" and exited 0, which is a green over quotes
    # nothing looked up. It is now the explicit flag only, and nothing in this tree passes it (docs/DECISIONS.md entry
    # 599).
    return arguments[0], arguments[1], kind, entries, allow_missing_repo, exceptions, supersessions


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


SUPERSESSIONS = "scripts/entry-block-supersessions.txt"
# The declarations whose evidence is a record-pass row live in a second file (docs/DECISIONS.md entry 927), and a pass that
# reads one file excuses half the record: the log pass never saw entry 704's declaration, so a line the record pass corrects
# read as missing in the code gate, and the record pass never saw the log's, so an exception above the ceiling was refused.
# Both passes read the union now. A path given with --supersessions replaces the union rather than joining it, because the
# rows that plant a declaration in a scratch file are proving what one file does (docs/DECISIONS.md entry 929).
RECORD_SUPERSESSIONS = "scripts/entry-block-supersessions-record.txt"


def skeleton(line: str) -> str:
    """A line with every number replaced by one placeholder, so two lines can be compared as shapes.

    A correction is the same line with a number moved - `forms_executed 19 of 156` to `19 of 158` - and a declaration that
    maps a line to a line of a different shape is not a correction at all. Without this, an unrelated line that happens to
    be in the log can be declared as the correction for anything, which is the hole a planted fence would walk through
    (docs/DECISIONS.md entry 909).
    """
    return re.sub(r"\d+", "<n>", line.strip())

PREFIX_SHARE = 0.40

# How deep a successor's line has to agree with the declared correction before it counts as the same line at an earlier
# tree. Six tokens is past the row name and the first figure of every line these declarations quote, so a line that shares
# them is the same line with a number moved, and a line that only shares the row name is not (docs/DECISIONS.md entry 921).
QUOTE_TOKENS = 6


def quotes_correction(body, declared_line: str) -> bool:
    """Whether the successor entry carries a line that is a rewrite of the correction the declaration states.

    The two sides of this comparison are not symmetrical and that is the whole point. The log side is line-exact, because
    the row either printed that line or it did not. The entry side is a quote inside a body of prose: entry 909 wrote
    `forms_executed 19 of 158` at its own tree and the row prints `19 of 174` today, so demanding the successor's text equal
    the declared field made every cut that grows the form table red - and it did, twice in one day. A successor's line counts
    when it agrees with the declared line at least QUOTE_TOKENS deep, clears PREFIX_SHARE on the same measure the log side
    uses, and is not a truncation of it. `body` is the successor entry's whole text in the supersession row and a set of its
    quoted lines in the fence-coverage check, so both shapes are read here (docs/DECISIONS.md entry 921).
    """
    candidates = body.splitlines() if isinstance(body, str) else list(body)
    declared = declared_line.strip()
    declared_tokens = skeleton(declared).split()
    for one in candidates:
        text = one.strip()
        if text == declared:
            return True
        if not text or is_strict_prefix(declared, text):
            continue
        agreed = 0
        for a, b in zip(skeleton(text).split(), declared_tokens):
            # A position the declaration marks as a moving count agrees with whatever the entry wrote there: the token is
            # how the declaration says this number is not a claim, and the entry's own text carries the digits it had
            # (docs/DECISIONS.md entry 927).
            if a != b and COUNT_TOKEN not in (a, b):
                break
            agreed += 1
        if agreed >= QUOTE_TOKENS and correction_share(declared, text) >= PREFIX_SHARE:
            return True
    return False

# The first line a synthetic log carries when it was built from entries' own blocks. Only a log that starts with this exact
# line is attributed by presence; anything else without row headers is attributed to nothing (docs/DECISIONS.md entry 915).
SYNTHETIC_MARKER = "entry blocks guard: this log was built from the blocks of the entries named, not by a gate run"


def correction_share(old_line: str, new_line: str) -> float:
    """How much of the longer line two lines agree on, token for token, before the first place they differ.

    Strict skeleton equality refused honest corrections whose wording was rewritten as well as their number - 713 rewrote
    the micro row's sample line when the differential block went to 32 instructions - and "whatever the superseding entry
    fences" is no test at all, because a cut can fence any line and call it the replacement. A rewrite shares the start of
    the line it replaces. The denominator is the longer of the two lines, not the shorter: a two-token prefix against a
    twenty-token line scores 1.00 on the shorter line, which is the hole that made an unrelated line look like a rewrite
    (docs/DECISIONS.md entry 915).
    """
    old_tokens = skeleton(old_line).split()
    new_tokens = skeleton(new_line).split()
    if not old_tokens or not new_tokens:
        return 0.0
    agreed = 0
    for old_token, new_token in zip(old_tokens, new_tokens):
        # A position the declaration marks as a moving count agrees whatever the log's digits are: the token is the
        # declaration's own way of saying "this number is not a claim" (docs/DECISIONS.md entry 927), and counting it as a
        # disagreement made a declaration share 20% with the line it corrects because the moving count sat near its front.
        if old_token != new_token and COUNT_TOKEN not in (old_token, new_token):
            break
        agreed += 1
    return agreed / max(len(old_tokens), len(new_tokens))

def is_strict_prefix(one: str, other: str) -> bool:
    """Whether one line's skeleton is a strict prefix of the other's, token for token.

    A truncation is not a rewrite. A five-token prefix of a thirteen-token refusal line scores 0.45 against the longer
    denominator, which clears a share threshold and is still not a correction: the "correction" is the old line with its
    tail cut off. The share test asks how much two lines agree on; this one asks whether the shorter is the longer with
    something missing, and refuses that whatever share it scores (docs/DECISIONS.md entry 915).
    """
    first = skeleton(one).split()
    second = skeleton(other).split()
    if not first or not second or first == second:
        return False
    shorter, longer = (first, second) if len(first) < len(second) else (second, first)
    return longer[: len(shorter)] == shorter


# A count in a quoted line that moves every time the thing it counts grows, written as this token in the declaration rather
# than as its digits. Ten declarations quote the p0 histogram's `forms_executed 19 of N`, and N is the size of the form table:
# every cut that covers a form moves it, so a declaration carrying the digits reds at the next cut and is refreshed by hand -
# which is a hand-kept list costing a slice of every cut, the defect the unnamed refusals stopped having when they became
# derived (docs/DECISIONS.md entries 916 and 927). The token relaxes one run of digits and nothing else: every other token of
# the line still has to match the log's line exactly, so a line with a wrong word, a wrong share or a wrong block count is
# still refused, and the token cannot cover a count that is wrong rather than merely different, because the count is not
# asserted here at all - the row that prints it computes it.
COUNT_TOKEN = "@count"


def line_matches(declared: str, actual: str) -> bool:
    """Whether a log line is the line a declaration names, with `@count` standing for one run of digits."""
    if declared == actual:
        return True
    if COUNT_TOKEN not in declared:
        return False
    pattern = re.escape(declared).replace(re.escape(COUNT_TOKEN), r"\d+")
    return re.fullmatch(pattern, actual) is not None


@functools.lru_cache(maxsize=1)
def OTHER_PASS_ROWS() -> frozenset:
    """The row names the record pass runs, read from the pass's own row list rather than kept here.

    A declaration naming one of these is evidence in the record pass and can never be reproduced in the code gate's log.
    Asking the pass that owns the list, rather than holding a copy of it, is what keeps the two files split without a third
    hand-kept list (docs/DECISIONS.md entry 927).
    """
    # Read from the pass's own row list rather than running it: a bare `bash` spawn is a bash this job did not choose, and
    # on the Windows runner it starts the WSL launcher instead of Git Bash (scripts/row-bare-bash.py, docs/DECISIONS.md entry
    # 927). A list that cannot be read is loud, because an empty set is indistinguishable from "no row belongs to the other
    # pass" and that is how a silent failure here cost a run.
    path = "scripts/record-gate.sh"
    try:
        text = open(path, encoding="utf-8").read()
    except OSError as error:
        raise RuntimeError(
            "entry block supersessions: {} could not be read ({}), so which rows belong to the record pass is unknown".format(
                path, error
            )
        )
    block = re.search(r"^ROWS=\((.*?)^\)", text, re.S | re.M)
    if block is None:
        raise RuntimeError(
            "entry block supersessions: {} has no ROWS=( ... ) block, so which rows belong to the record pass is unknown".format(
                path
            )
        )
    names = set()
    for line in block.group(1).splitlines():
        parts = line.strip().strip('"').split()
        if len(parts) >= 2 and parts[0] in ("bash", "python3"):
            names.add(" ".join(parts[:2]))
    if not names:
        raise RuntimeError(
            "entry block supersessions: {}'s ROWS block named no row, so the list was not read".format(path)
        )
    return frozenset(names)


def printed_by(log_lines: list, row_name: str, line: str) -> bool:
    """Whether `line` appears inside the block this log attributes to `row_name`.

    A gate log names the row above its output with a `==== <row>` header, so a correction has to sit under the header of
    the row the declaration names rather than anywhere in the file. That is the difference between "this row printed it"
    and "some row printed it", and only the first is evidence about the row a reader is sent to (docs/DECISIONS.md entry
    909).
    """
    # A declaration names its row one of two ways. A command path (`bash scripts/row-x.sh`) is the row's own name and
    # appears in the log's `====` header. A gate name (`cargo example jni`) is the name the row prints in its skip line,
    # which never appears as a header on a host where the row runs - so for that form the header has to contain the name's
    # words, and the declaration is still held to the row it names rather than to the file at large (docs/DECISIONS.md
    # entry 905).
    path_shaped = row_name.startswith("bash scripts/") or row_name.startswith("python3 scripts/")
    words = [word for word in row_name.split() if word]
    # A log built from entries' own blocks carries no row headers, so there is nothing for a gate-name row to be attributed
    # against. The first version of this exception said "no headers at all", and that was too wide: a file holding one
    # fence's own text covered that fence, which is circular and makes "covered by a log" mean nothing about a row. So the
    # exception is scoped to the log the block guard builds, which says what it is in its first line. Any other file
    # without headers is attributed to nothing, as before (docs/DECISIONS.md entry 915).
    if log_lines and log_lines[0].strip() == SYNTHETIC_MARKER and not path_shaped:
        return any(entry.strip() == line.strip() for entry in log_lines)
    inside = False
    for entry in log_lines:
        if entry.startswith("==== "):
            inside = (row_name in entry) if path_shaped else all(word in entry for word in words)
            continue
        if inside and line_matches(line.strip(), entry.strip()):
            return True
    return False


def row_ran_and_dropped(log_lines: list, row_name: str, old_line: str) -> tuple:
    """(ran, dropped, why): whether the named row ran in this pass and no longer prints the line a `none` declaration names.

    `none` says the line has no counterpart because the row stopped printing it. Three things make that evidence rather than
    an assertion: the row ran in this pass, its output no longer carries the old line, and no line it does print clears the
    rewrite threshold against the old line. The third is what separates a line that stopped being printed from a number that
    merely moved: without it, declaring the p0 histogram summary at `19 of 156` as `none` was accepted while the row printed
    `19 of 158`, because the exact text was gone and nothing asked how close the printed line was (docs/DECISIONS.md entry
    915). A row that never ran cannot excuse a fence at all.
    """
    path_shaped = row_name.startswith("bash scripts/") or row_name.startswith("python3 scripts/")
    words = [word for word in row_name.split() if word]
    inside = False
    produced = 0
    closest = (0.0, "")
    for entry in log_lines:
        if entry.startswith("==== "):
            inside = (row_name in entry) if path_shaped else all(word in entry for word in words)
            continue
        if inside and entry.strip():
            produced += 1
            if entry.strip() == old_line.strip():
                return True, False, "the row still prints the line it declares has no counterpart"
            share = correction_share(old_line, entry.strip())
            if share > closest[0]:
                closest = (share, entry.strip())
    if not produced:
        return False, False, "the row named did not run in this pass, so it cannot say the line is gone"
    if closest[0] >= PREFIX_SHARE:
        return True, False, "the row prints a line that clears the {:.0%} rewrite threshold against it ({:.0%}: {})".format(
            PREFIX_SHARE, closest[0], closest[1][:120]
        )
    return True, True, ""


def read_supersessions(paths, found: dict, log_lines: list, kind: str, wanted: list = None) -> tuple:
    """(by_entry, declared, defects, not_judged, applied) read from scripts/entry-block-supersessions.txt.

    A supersession says a quoted line a later entry records as superseded can no longer be in the log, and names the line it
    moved to. Everything about it is checked here rather than trusted: the successor has to exist and be newer, the old line
    has to be absent from the log, the new line has to be in it, and the successor has to quote the new line. A declaration
    that fails any of those is a defect and the row exits non-zero, so this cannot be used to excuse a line that is simply
    missing (docs/DECISIONS.md entry 498).

    A declaration also names the row that reproduces the correction, and it is judged only when that row ran in this log.
    A pass can be a log pass whose producing row cannot run on that platform - gate-windows is one, and the row that prints
    entry 147's correction is Linux-only - and a log that never had a chance to hold the correction is not evidence about
    it. The evidence that the row ran is the skip line the gate prints for it (`<name>: skipped, ...`), which is why the
    declaration names the row by that name rather than by its command (docs/DECISIONS.md entry 503).
    """
    by_entry = {}
    declared = 0
    counterparts_absent = 0
    replacements = 0
    defects = 0
    not_judged = 0
    # Counted, not derived. The summary used to subtract the not-judged count from the number of superseded entries, which
    # are different things - two declarations for one entry subtract to -1 - and a summary a reader cannot add up is a
    # summary they stop reading (docs/DECISIONS.md entry 504).
    applied = 0
    if kind != "log":
        # A supersession is judged only in the pass whose log could contain the correction: the log pass. The probe-guard
        # and record passes read different files, and asking them to reproduce a gate line fails a job for a mechanism it
        # never ran - which is what happened to 499 on the probe-guard job (docs/DECISIONS.md entry 501). The count is
        # returned so the pass can say it did not judge rather than leaving the reader to assume it passed.
        # The declarations are still read here, from every file the pass reads, because the ceiling rule needs them: an
        # exception above the ceiling is allowed only when a newer entry records the line as superseded, and a pass that
        # read one file refused the exceptions whose declaration lives in the other (docs/DECISIONS.md entry 929).
        for one_path in paths:
            try:
                text = open(one_path, encoding="utf-8").read()
            except (OSError, ValueError):
                continue
            for line in text.splitlines():
                if not line.strip() or line.lstrip().startswith("#"):
                    continue
                fields = line.split("\t")
                if len(fields) != 5:
                    continue
                declared += 1
                if fields[0].isdigit():
                    by_entry.setdefault(int(fields[0]), {})[fields[3].replace("\\t", "\t")] = fields[4].replace("\\t", "\t")
        return by_entry, declared, 0, declared, 0
    present = {one.strip() for one in log_lines}
    lines_of = []
    for one_path in paths:
        try:
            lines_of.extend((one_path, one) for one in open(one_path, encoding="utf-8").read().splitlines())
        except (OSError, ValueError):
            print("entry block supersessions: {} cannot be read, so no line is superseded".format(one_path))
            defects += 1
    for path, line in lines_of:
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) != 5:
            print(
                "entry block supersessions: {}: a declaration needs five tab-separated fields - the superseded entry, the "
                "successor entry, the row that reproduces the correction, the old line and the new line - not {}".format(
                    path, len(fields)
                )
            )
            defects += 1
            continue
        old_entry, new_entry, row_name, old_line, new_line = fields
        # A quoted line can contain a tab - the P0 histogram prints "unsupported eor<TAB>w8, w8, w9" - and a real tab would
        # split the field, so the file writes \t and the reader puts the tab back. Without this the format cannot describe a
        # line whose own text contains the separator, which is a silence about exactly the lines a row prints most
        # (docs/DECISIONS.md entry 716).
        old_line = old_line.replace("\\t", "\t")
        new_line = new_line.replace("\\t", "\t")
        if not old_entry.isdigit() or not new_entry.isdigit():
            print("entry block supersessions: {}: the two entry numbers have to be numbers, not {!r} and {!r}".format(path, old_entry, new_entry))
            defects += 1
            continue
        # A fifth field of `none` says the old line has no counterpart in the successor, which is true of a figure that
        # stopped being printed because the thing it measured stopped happening: pointing the cell at the nearest new line
        # would tell a reader two lines are related when they are not (docs/DECISIONS.md entry 742).
        # A new line written as `replace:` and then the line is a replacement rather than a rewrite: the row stopped printing
        # one statement and prints another, which is what a frontier that used to refuse at six blocks and now returns after
        # seven is. A rewrite keeps the shape of the line it replaces and a replacement does not, so the token share is not
        # asked of it - word-smithing a different statement until it shares 40% of its tokens would be dressing a new claim
        # up as an old one (docs/DECISIONS.md entry 933).
        replacement = new_line.startswith("replace:")
        if replacement:
            new_line = new_line[len("replace:"):]
        no_counterpart = new_line.strip() == "none"
        if no_counterpart:
            new_line = ""
        declared += 1
        old_n, new_n = int(old_entry), int(new_entry)
        if new_n not in found:
            print("entry block supersessions: entry {} is named as the successor of {} and docs/DECISIONS.md does not define it".format(new_n, old_n))
            defects += 1
            continue
        if new_n <= old_n:
            print("entry block supersessions: entry {} is named as the successor of {} and is not newer".format(new_n, old_n))
            defects += 1
            continue
        # The row that reproduces the correction has to have run here. Gate-windows is a log pass whose producing row is
        # Linux-only: it skips there, so its log cannot hold the correction and the absence is not a defect. Judging it
        # anyway is what made gate-windows red on 502 (docs/DECISIONS.md entry 503).
        # The row named has to be a row this log has at all. A declaration whose third field is a command path for a row
        # the gate names by its own printed name resolves to nothing here, and the checks below would then report the
        # correction as not reproduced - a different diagnosis from the one that is true, which is how a one-word mistake
        # in a declaration cost a Windows cycle (docs/DECISIONS.md entry 775).
        # Only a field written as a command path is held to appearing in a row header. A field written as the name the row
        # prints in its skip line never appears as a header on a host where the row runs, so demanding a header for it would
        # refuse the declaration this format asks for (docs/DECISIONS.md entry 775).
        path_shaped = row_name.startswith("bash scripts/") or row_name.startswith("python3 scripts/")
        if path_shaped and not any(row_name in one for one in log_lines) and row_name in OTHER_PASS_ROWS():
            # The declaration belongs to the other pass: its evidence is a row that pass runs, and this log could never
            # hold it. The declarations are split by the pass that prints the line they quote (docs/DECISIONS.md entry
            # 927), so a declaration from the other file is not judged here rather than reported as a missing correction -
            # which is what a shared file made every pass do to the other's declarations.
            not_judged += 1
            print(
                "entry block supersessions: the supersession for entry {} is not judged in this pass because {} is a row "
                "the record pass runs, and this is not that pass's log".format(old_n, row_name)
            )
            by_entry.setdefault(old_n, {})[old_line] = new_line
            continue
        if path_shaped and not any(row_name in one for one in log_lines):
            print(
                "entry block supersessions: the row named {} is not a row in this log, so the correction entry {} names "
                "for entry {} cannot be judged here and the declaration is refused".format(row_name, new_n, old_n)
            )
            defects += 1
            continue
        skip_line = next((one for one in log_lines if one.startswith(row_name + ": skipped,")), None)
        if skip_line is not None:
            not_judged += 1
            print(
                "entry block supersessions: the supersession for entry {} is not judged because the row that reproduces "
                "the correction ({}) skipped in this log: {}".format(old_n, row_name, skip_line)
            )
            # The line is still excused here: this pass cannot decide it, and a line left to read as missing would refuse
            # the exception above the ceiling and redden a job for a correction its log could never hold. The count says
            # it was not judged, so the excuse is visible rather than silent.
            by_entry.setdefault(old_n, {})[old_line] = new_line
            continue
        if old_line.strip() in present:
            print("entry block supersessions: the line declared superseded in entry {} is in the log, so the supersession is unnecessary".format(old_n))
            defects += 1
            continue
        if no_counterpart:
            # `none` is only honest when the row printed nothing for that entry in this pass: the line has no counterpart
            # because the row stopped printing it, which is evidence about the row rather than an assertion about the line
            # (docs/DECISIONS.md entry 905).
            # A `none` declaration has no successor, so nothing here asks what a later entry quotes: the row ran and the
            # line is gone from its output, which is the whole claim (docs/DECISIONS.md entry 905).
            ran, dropped, why = row_ran_and_dropped(log_lines, row_name, old_line)
            if not (ran and dropped):
                print(
                    "entry block supersessions: entry {} declares that its line has no counterpart, and {}: {}".format(
                        old_n, row_name, why
                    )
                )
                defects += 1
                continue
            by_entry.setdefault(old_n, {})[old_line] = new_line
            counterparts_absent += 1
            applied += 1
            continue
        if not any(line_matches(new_line.strip(), one) for one in present):
            print("entry block supersessions: the correction entry {} names for entry {} is not in the log, so it is not reproduced by a row".format(new_n, old_n))
            defects += 1
            continue
        # The correction has to be a rewrite of the line it replaces, and the old line is already required to be gone from
        # this log above, so the pair says "this line stopped being printed and this one replaced it". A rewrite keeps the
        # start of the line: the share is measured on the skeleton, so a number that moved does not count against it
        # (docs/DECISIONS.md entry 905).
        share = correction_share(old_line, new_line)
        if replacement:
            # Everything a replacement owes has been checked by here: the old line is gone from the log, the new line is in
            # it, the row the declaration names printed it, and the successor quotes it. What a replacement does not owe is
            # the shape of the line it replaced.
            by_entry.setdefault(old_n, {})[old_line] = new_line
            applied += 1
            replacements = replacements + 1
            continue
        if is_strict_prefix(old_line, new_line):
            print(
                "entry block supersessions: the correction entry {} names for entry {} is the line it replaces with its "
                "tail cut off - one skeleton is a strict prefix of the other - so it is a truncation rather than a "
                "rewrite, whatever share it scores ({:.0%})".format(new_n, old_n, share)
            )
            defects += 1
            continue
        if share < PREFIX_SHARE:
            print(
                "entry block supersessions: the correction entry {} names for entry {} shares only {:.0%} of its tokens "
                "with the line it replaces, below the {:.0%} a rewrite keeps, so it is another line rather than a "
                "correction of this one".format(new_n, old_n, share, PREFIX_SHARE)
            )
            defects += 1
            continue
        # And it has to be the row the declaration names that printed it, not merely a line somewhere in the log.
        if not printed_by(log_lines, row_name, new_line):
            print(
                "entry block supersessions: the correction entry {} names for entry {} is in the log but not under the "
                "header of {}, which is the row the declaration says printed it".format(new_n, old_n, row_name)
            )
            defects += 1
            continue
        if not quotes_correction(found[new_n], new_line):
            print("entry block supersessions: entry {} does not quote the correction it is named as the successor for, so a reader following the number finds nothing".format(new_n))
            defects += 1
            continue
        by_entry.setdefault(old_n, {})[old_line] = new_line
        applied += 1
    if replacements:
        print(
            "entry block supersessions: {} declaration(s) are replacements, whose new line does not keep the shape of the "
            "line it replaces".format(replacements)
        )
    if counterparts_absent:
        print(
            "entry block supersessions: {} declaration(s) say the superseded line has no counterpart, so no "
            "correction is looked for".format(counterparts_absent)
        )
    return by_entry, declared, defects, not_judged, applied


def read_exceptions(path: str, found: dict, log_lines: list, kind: str, superseded: dict = None) -> tuple:
    """(by_entry, declared_here, other_kind, defects, ceiling) read from scripts/entry-block-exceptions.txt.

    `by_entry` maps an entry number to the lines this file excuses in it, so a check can skip those and check the rest.
    Everything else is a count the row prints, and `defects` is what makes the file itself checkable: a declaration
    that excuses nothing, or excuses a line the log does print, is a way to silence a quote that is fine.
    """
    by_entry = {}
    declared_here = 0
    other_kind = 0
    above_ceiling_superseded = 0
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
        exception_line = quoted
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
        if exception_kind not in EXCEPTION_KINDS:
            print(
                "entry block exceptions: {} line {}: the kind is {!r}, and this file excuses lines checked against a "
                "log - one of {} - because a record quote is checked against the record".format(
                    path, number, exception_kind, ", ".join(EXCEPTION_KINDS)
                )
            )
            defects += 1
            continue
        if exception_kind != kind:
            other_kind += 1
            continue
        if not reason:
            print(
                "entry block exceptions: {} line {}: the exception for entry {} carries no reason, and a line with no "
                "reason is a quote somebody stopped defending".format(path, number, entry_number)
            )
            defects += 1
            continue
        if ceiling is not None and entry_number > ceiling:
            # Above the ceiling, and the ceiling is no longer a number that decides on its own: an exception up here is
            # allowed only when a newer entry records this exact line as superseded and quotes the line it moved to, which
            # read_supersessions has already checked against the log. The rule is "no exception without a superseding
            # entry", so the excuse and the correction are the same fact rather than two files agreeing by luck
            # (docs/DECISIONS.md entry 498).
            if superseded and exception_line in superseded.get(entry_number, {}):
                above_ceiling_superseded += 1
            else:
                print(
                    "entry block exceptions: {} line {}: entry {} is above this file's ceiling of {}, and no newer entry "
                    "records that line as superseded with a quote of what it moved to - so a quote a later bundle changes "
                    "is fixed in that entry rather than excused here".format(path, number, entry_number, ceiling)
                )
                defects += 1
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


_POSITIONS: dict = {}


def positions_for(log_lines: list) -> dict:
    """Line to the positions it occupies in the log, built once for the log rather than once for every entry."""
    key = id(log_lines)
    index = _POSITIONS.get(key)
    if index is None:
        index = {}
        for position, line in enumerate(log_lines):
            index.setdefault(line, []).append(position)
        _POSITIONS[key] = index
    return index


def check_log(entry: str, number: int, kind: str, log_lines: list, excepted: dict = None, superseded: dict = None) -> tuple:
    """(lines missing from the log, lines excused) for this entry, and one printed line per entry."""
    blocks = [(line, body) for line, info, body in blocks_in(entry, number) if kind_of(info) == kind]
    other = sum(1 for _, info, _ in blocks_in(entry, number) if kind_of(info) != kind)

    # Each non-empty line of a block has to appear in the log as a whole line, in the block's order. Whole
    # lines rather than the block as one string, because a block may gather lines from rows that are not
    # adjacent in the log; and whole lines rather than substrings, because an abridged line is a substring of
    # the printed one and a substring test would pass it.
    # The index is built once per log, not once per entry: the lookup below is already bisected, but the index itself was rebuilt
    # for every entry, so the cost was entries times log and the row spent minutes on an 8302-line log (docs/DECISIONS.md entry 550).
    positions = positions_for(log_lines)
    missing = 0
    excused = 0
    superseded_lines = 0
    for line_number, body in blocks:
        if not "\n".join(body).strip():
            continue
        cursor = 0
        block_lines = [line for line in body if line.strip()]
        for offset, line in enumerate(block_lines):
            if excepted and line in excepted:
                excused += 1
                continue
            # A line a later entry records as superseded: excused here, with the correction checked by
            # read_supersessions before this pass runs, so this cannot hide a line that is merely missing.
            if superseded and line in superseded:
                superseded_lines += 1
                continue
            # Bisect rather than a scan: a line that appears thousands of times made this quadratic, and the row spent
            # minutes of CPU instead of printing a verdict, which cost two whole gate runs before it was measured
            # (docs/DECISIONS.md entry 441).
            found = positions.get(line, [])
            at = bisect.bisect_left(found, cursor)
            hits = found[at:]
            if not hits:
                missing += 1
                # A line the log does print, after the one before it in this block, is an ordering defect and not a missing
                # line: the cursor only moves forward, so a block whose lines are in a different order from the log reports
                # its last line as absent however exactly it is printed. Saying so turns a hunt for a missing line into a
                # one-line swap (docs/DECISIONS.md entry 924).
                if found:
                    print(
                        "entry block line out of order: entry {} of docs/DECISIONS.md, block at line {}, its line {} is in the "
                        "log at {} but before this block's previous match at {} - the cursor only moves forward, so the block's "
                        "lines have to be in the log's order: {}".format(
                            number, line_number, offset + 1, found[0], cursor - 1, line[:100]
                        )
                    )
                else:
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
    # A block of another kind is not judged by a step that reads one log, and saying so by name is the difference between a
    # skip a reader can see and one they have to infer from a count (docs/DECISIONS.md entry 808).
    if other:
        for _, info, body in [b for b in blocks_in(entry, number) if kind_of(b[1]) != kind]:
            first = next((line for line in body if line.strip()), "")
            print(
                "entry {}: 1 block of another kind is not judged here, because this step reads the {} log and the block is {}: {}".format(
                    number, "code" if kind == "log" else kind, kind_of(info) or "of no declared kind", first[:120]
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
    started = time.monotonic()
    completed = subprocess.run(["git", "-C", root] + arguments, capture_output=True, text=True, encoding="utf-8")
    if os.environ.get("ENTRY_BLOCKS_TIMING"):
        print("TIMING {:.3f}s git {}".format(time.monotonic() - started, " ".join(arguments)[:60]), file=sys.stderr)
    return completed.returncode, completed.stdout


@functools.lru_cache(maxsize=None)
def anchor_for(root: str, line: str) -> tuple:
    """(returncode, stdout) for the newest commit whose diff changed how many times the document holds that line, read
    once per line: the same quoted line recurs across entries, and each search was a git invocation walking the whole
    history (docs/DECISIONS.md entry 645). `-n 1` stops the walk at the first such commit, which is the anchor the check
    asks for - a commit that has the line - and the walk used to run to the end of history to print the same answer."""
    return git(root, ["log", "-S", line, "-n", "1", "--format=%H", "--", "docs/DECISIONS.md"])


@functools.lru_cache(maxsize=None)
def document_at(root: str, sha: str) -> set:
    """The lines of docs/DECISIONS.md at that commit, read once per sha: many entries quote the same commit, and each
    read is a git invocation (docs/DECISIONS.md entry 571)."""
    code, text = git(root, ["show", "{}:docs/DECISIONS.md".format(sha)])
    if code != 0:
        return None
    return set(text.splitlines())


def check_record(
    entry: str, number: int, root: str, repo: bool, allow_missing: bool, current: set = None
) -> tuple:
    """(blocks checked, missing, skipped) for the record quotes in this entry."""
    record_blocks = [(line, info, body) for line, info, body in blocks_in(entry, number) if kind_of(info) == "record"]
    if not record_blocks:
        return 0, 0, 0
    if not repo:
        # A snapshot is a tree cut from a commit and sent without .git, so it cannot check a quote against history. It
        # says which commit it is and skips with that reason, and the gate counts the skip; a tree with no repository and
        # no marker is a broken checkout, not a snapshot, and fails (docs/DECISIONS.md entry 600).
        marker = os.path.join(root, "SNAPSHOT")
        if os.path.isfile(marker):
            cut = ""
            for line in open(marker, encoding="utf-8", errors="replace"):
                if line.startswith("commit "):
                    cut = line.split(None, 1)[1].strip()
            if cut:
                print(
                    "entry-blocks: skipped, this tree is a snapshot cut from {} and carries no history to check its "
                    "record quotes against".format(cut)
                )
                return 0, 0, len(record_blocks)
        if not allow_missing:
            print(
                "entry-blocks: entry {} carries {} record quote(s) and this tree has no repository to check them "
                "against".format(number, len(record_blocks))
            )
            sys.exit(1)
        print("record quotes in entry {}: {}, not checked: no repository in this tree".format(number, len(record_blocks)))
        return 0, 0, len(record_blocks)

    # A record quote with no sha is checked against this file's history, and a shallow clone has no history: every line
    # in the tip document was "added" by the one commit it carries, so `git log -S` finds that commit for a line that
    # never existed and the row reports a clean sweep over quotes it never searched (docs/DECISIONS.md entry 595). The
    # row says so instead, and fails, because a green that measured nothing is the defect this file exists to catch.
    code, shallow = git(root, ["rev-parse", "--is-shallow-repository"])
    if code == 0 and shallow.strip() == "true":
        print(
            "entry-blocks: this repository is a shallow clone, so it has no history to search and these {} record "
            "quote(s) measured nothing; the history form needs a full clone".format(len(record_blocks))
        )
        sys.exit(1)

    missing = 0
    for line_number, info, body in record_blocks:
        sha = info[len("record") :].strip()
        if sha:
            present = document_at(root, sha)
            if present is None:
                print(
                    "record quote: entry {} of docs/DECISIONS.md, block at line {}: the sha {} does not resolve in "
                    "this repository".format(number, line_number, sha)
                )
                missing += 1
                continue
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
                # A line the document holds **more than once** is a line the fence did not supply itself: the quote
                # puts one copy there, so a second copy is the record's own. Only a line that appears once - which means
                # the fence may be its only home, and the quote may be quoting itself - needs the history search, and
                # that search is a git invocation per line, which is what made this row cost about seven seconds per
                # entry (docs/DECISIONS.md entry 571). The first version of this shortcut tested membership alone and
                # passed a fabricated quote, because the fence had put the line in the document it was tested against.
                if current is not None and current.get(line, 0) >= 2:
                    continue
                # The record as committed holds the line: one `git show` for the whole run, because document_at is
                # memoised per sha, against 1.1 s per line for the history search below. It is the same question - is
                # this line in the record rather than only in the fence - answered from the commit the entry is being
                # added on top of, where the fence's own lines are not yet present (docs/DECISIONS.md entry 645). The
                # history search stays for a line the record once held and no longer does.
                committed = document_at(root, "HEAD")
                if committed and line in committed:
                    continue
                code, text = anchor_for(root, line)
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
    decisions_path, log_path, kind, wanted, allow_missing, exceptions_path, supersessions_path = parse_arguments()
    text = open(decisions_path, encoding="utf-8").read()
    found = entries_in(text)
    if not found:
        print("entry-blocks: no entry heading found in " + decisions_path)
        return 1
    if not wanted:
        wanted = [str(max(found))]

    current_lines = collections.Counter(text.splitlines())
    root = os.path.dirname(os.path.dirname(os.path.abspath(decisions_path)))
    repo = git(root, ["rev-parse", "--git-dir"])[0] == 0

    log_lines = []
    if kind != "record":
        log_lines = open(log_path, encoding="utf-8", errors="replace").read().splitlines()

    # The declared exceptions, read before anything is checked so a declaration that excuses nothing is refused here
    # rather than passing as a green run. `defects` is added to the exit status: an exception file that does not hold
    # what it says is a hole in this guard, whatever the fences do.
    # The supersessions first: an exception above the ceiling is allowed only when a newer entry records the line as
    # superseded, so the ceiling rule needs to know about supersessions before it judges an exception
    # (docs/DECISIONS.md entry 498).
    superseded, superseded_here, supersession_defects, supersession_unjudged, supersession_applied = read_supersessions(
        [supersessions_path] if supersessions_path else [SUPERSESSIONS, RECORD_SUPERSESSIONS], found, log_lines, kind, wanted
    )
    defects = supersession_defects
    if superseded_here:
        summary = "entry block supersessions: {} declared, {} applied in this pass, {} not judged".format(
            superseded_here, supersession_applied, supersession_unjudged
        )
        if supersession_unjudged:
            summary += " because " + (
                "this pass's log is not the one the correction is reproduced in"
                if kind != "log"
                else "the row that reproduces the correction skipped in this log"
            )
        print(summary)
    excepted, declared_here, other_kind, defects_here, ceiling = read_exceptions(
        exceptions_path, found, log_lines, kind, superseded
    )
    defects += defects_here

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
            blocks, miss, skip = check_record(entry, int(number), root, repo, allow_missing, current_lines)
            checked += blocks
            missing += miss
            skipped += skip
        else:
            # How many blocks of this kind the entry actually carries, so the list's scope can be reported and a list
            # that names entries with no block of this kind cannot pass as a check that found nothing to object to
            # (docs/DECISIONS.md entry 700).
            checked += sum(1 for _line, info, _body in blocks_in(entry, int(number)) if kind_of(info) == kind)
            miss, excused = check_log(
                entry, int(number), kind, log_lines, excepted.get(int(number)), superseded.get(int(number))
            )
            missing += miss
            applied += excused
    if kind == "record":
        print(
            "record quotes: {} checked, {} with a line not in the record, {} not checked here".format(
                checked, missing, skipped
            )
        )
    if checked == 0:
        print(
            "entry-blocks: this list is scoped to nothing: none of the {} entr(ies) it names carries a {} block, so this "
            "step would pass while checking nothing. That is a configuration error in the step's entry list, not a clean "
            "run, and it is the shape that left three cuts with no Windows gate (docs/DECISIONS.md entry 700)".format(
                len(wanted), kind
            )
        )
        return 1
    print("entry blocks checked: {} block(s) of kind {}".format(checked, kind))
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
