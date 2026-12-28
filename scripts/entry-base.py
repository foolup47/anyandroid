#!/usr/bin/env python3
"""The base a record row compares against, resolved in one place so two rows cannot disagree about it.

A row whose base is `HEAD~1` cannot see an edit made across two commits: by the time the last commit of a push is checked the
edit is one commit behind it. A row whose base is `origin/main` cannot see anything in CI, because every gate job checks out
with full history on a push to main, so the remote's main resolves to the pushed tip, which is HEAD, and the row compares
the record with itself and reports it unchanged. `scripts/row-entry-tree-corrections.sh` records the second of those in its
own header, from when it compared against `git diff origin/main` and went red forever after the push (docs/DECISIONS.md
entry 553).

So the base is the push's own: `GITHUB_EVENT_BEFORE` when it names a commit, then an explicit `--base`, and a failure when
neither does. There is no fallback, because a fallback is what makes the row's own sentence untrue: "the entries are
unchanged from X" is only a verdict when X is the commit the cut is measured from.

Two traps are named here rather than left to the next reader. `GITHUB_EVENT_BEFORE` is forty zeros on a dispatch and on a
branch's first push, which is not a commit and must be treated as no base at all. And a base that resolves to HEAD, or to an
ancestor with no commits between it and HEAD, is the commit being checked: that is never a valid verdict, so it is refused
rather than reported as unchanged.

usage (from a row):
    import entry_base  # or load it by path, since the file name has a dash
    base, how = entry_base.resolve(explicit)
    problem = entry_base.guard(base)
"""
import os
import subprocess

ZERO = "0" * 40


def _git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def resolve(explicit=None):
    """(base sha, how it was chosen), or (None, the sentence saying why there is no base)."""
    env = os.environ.get("GITHUB_EVENT_BEFORE", "").strip()
    tried = []
    if env and set(env) == {"0"}:
        tried.append("GITHUB_EVENT_BEFORE is all zeros, which a dispatch or a branch's first push sets, so it is no base")
    elif env:
        found = _git("rev-parse", "--verify", env + "^{commit}")
        if found.returncode == 0:
            return found.stdout.strip(), "GITHUB_EVENT_BEFORE"
        tried.append("GITHUB_EVENT_BEFORE names %s, which is not a commit in this clone" % env[:12])
    if explicit:
        found = _git("rev-parse", "--verify", explicit + "^{commit}")
        if found.returncode == 0:
            return found.stdout.strip(), "the --base this run was given"
        tried.append("--base names %s, which is not a commit in this clone" % explicit[:12])
    # The gate computes one base for every record row and exports it, so a local pass and a CI pass measure the same range
    # without each row inventing a fallback of its own.
    gate = os.environ.get("ENTRY_BASE", "").strip()
    if gate:
        found = _git("rev-parse", "--verify", gate + "^{commit}")
        if found.returncode == 0:
            return found.stdout.strip(), "the base the gate computed for this run"
        tried.append("ENTRY_BASE names %s, which is not a commit in this clone" % gate[:12])
    if not tried:
        tried.append("neither GITHUB_EVENT_BEFORE nor --base is set")
    return None, "there is no base to measure this cut from, so this run cannot see what changed: " + "; ".join(tried)


def guard(base):
    """None when this base can see the cut, else the sentence saying it cannot."""
    head = _git("rev-parse", "HEAD").stdout.strip()
    if base == head:
        return ("the base %s is the commit being checked, so comparing the record with itself would report it unchanged "
                "and this run cannot see the cut" % base[:12])
    count = _git("rev-list", "--count", "%s..HEAD" % base)
    if count.returncode == 0 and count.stdout.strip() == "0":
        return ("the base %s has no commits between it and HEAD, so this run cannot see the cut" % base[:12])
    return None


def distance(base):
    """How many commits the cut is, for the success line a reader checks the base against."""
    count = _git("rev-list", "--count", "%s..HEAD" % base)
    return count.stdout.strip() if count.returncode == 0 else "an unreadable number of"
