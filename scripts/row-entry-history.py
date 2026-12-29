#!/usr/bin/env python3
"""Refuse a change to an entry above the newest block that the new entries do not quote verbatim (docs/DECISIONS.md entry 550).

Entry 550 records the defect this row exists for: a stamping step that replaced on a value instead of a position wrote a
tree hash into an older entry's prose, so a sentence about entry 548's defect came to carry a hash that did not exist
when 548 was written. It was closed by a sentence, and it recurred in the 637/638 cut - this time by hand, by a global
replacement over the file - which is the argument for a row rather than another sentence.

What the row requires: between the commit the cut is pushed on and this tree, no line above the newest entry block may
change unless the new entries quote it. An appended entry adds lines and removes none, so it passes. An edit to an old entry
passes only when the entry that edits it quotes the sentence it replaces, which is the convention the entries already follow.
The newest block is exempt, because the stamp writes the tree line there.

The base is the commit the cut is pushed on - the remote's main, or an explicit `--base` - and not `HEAD~1`. A check whose
scope is one commit cannot see a change made across two: an edit that lands in an earlier commit of the same push is
already behind the comparison by the time the last commit is checked, so it passes unexamined. That is not a hypothetical.
In one session it would have excused two cuts - entry 831's amendment, and 833 before that amendment was reverted - and the
row reported green on both while the edit sat one commit back (docs/DECISIONS.md entry 837).

usage: row-entry-history.py [--base SHA] [--self-test]
"""
import difflib
import importlib.util
import os
import re
import subprocess
import sys

HEADING = re.compile(r"^## \d+\.")


def entry_base_module():
    """The one resolver of a record row's base, imported by path because its file name has a dash."""
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location("entry_base", os.path.join(here, "entry-base.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def newest_start(lines):
    start = 0
    for i, line in enumerate(lines):
        if HEADING.match(line):
            start = i
    return start


def compare(base, path="docs/DECISIONS.md"):
    """(failures, above) for the diff from `base` to the working file, as the row reports them."""
    try:
        previous = subprocess.run(["git", "show", "%s:%s" % (base, path)],
                                  capture_output=True, text=True, encoding="utf-8", check=True).stdout
    except subprocess.CalledProcessError:
        # A shallow clone cannot answer this question, and "skipped" reads as "nothing to see" when it means "no verdict".
        # A bundle from such a clone is not evidence (docs/DECISIONS.md entry 796).
        return None, 0
    with open(path, encoding="utf-8") as f:
        current = f.read()
    # Module level, because main() reads them after this returns: they were local here, and the row crashed with
    # `NameError: name 'old' is not defined` the first time an older entry was edited, which is the only path that reaches
    # that line (docs/DECISIONS.md entry 874).
    global old, new
    old, new = previous.splitlines(), current.splitlines()
    if old == new:
        return [], 0
    exempt_from = newest_start(old) + 1
    matcher = difflib.SequenceMatcher(a=old, b=new, autojunk=False)
    added = set()
    removed = []
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag in ("insert", "replace"):
            added.update(new[j1:j2])
        if tag in ("delete", "replace"):
            removed.extend((i + 1, old[i]) for i in range(i1, i2))
    # A line counts as quoted when it appears as a line of the new entries, or inside one of them: the convention is to
    # quote the old sentence and state the replacement, and a quote inside a paragraph is the same act.
    # `exempt_from` is the first line of the newest block in the old file, so the lines this row is about are the ones
    # BELOW that number: everything above the newest block. The first version had this the other way round and reported
    # "0 line(s) changed" for every tree, which is the defect this row exists to catch, one level up.
    unquoted = [(n, text) for n, text in removed
                if n < exempt_from and not any(text.strip() and text.strip() in line for line in added)]
    above = [1 for n, _ in removed if n < exempt_from]
    return unquoted, len(above)


def self_test():
    """Two commits, one edit: the shape HEAD~1 cannot see. Written and run here, on every host."""
    import os
    import tempfile
    failures = 0
    with tempfile.TemporaryDirectory() as directory:
        def run(*args):
            subprocess.run(args, cwd=directory, check=True, capture_output=True, text=True)
        run("git", "init", "-q")
        run("git", "config", "user.email", "row@example.invalid")
        run("git", "config", "user.name", "row")
        os.makedirs(os.path.join(directory, "docs"), exist_ok=True)
        path = os.path.join(directory, "docs", "DECISIONS.md")
        with open(path, "w", encoding="utf-8") as f:
            f.write("## 1. An old entry\n\nthe sentence that will be edited\n\n## 2. The newest entry\n\nbody\n")
        run("git", "add", "-A")
        run("git", "commit", "-q", "-m", "base")
        base = subprocess.run(["git", "rev-parse", "HEAD"], cwd=directory, capture_output=True, text=True, check=True).stdout.strip()
        # commit two edits the old entry, and commit three appends a new one: HEAD~1 at the last commit is the edit, so a
        # one-commit check sees only the append.
        with open(path, "w", encoding="utf-8") as f:
            f.write("## 1. An old entry\n\nthe sentence that was edited without a quote\n\n## 2. The newest entry\n\nbody\n")
        run("git", "commit", "-q", "-am", "edit an old entry")
        edit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=directory, capture_output=True, text=True, check=True).stdout.strip()
        with open(path, "a", encoding="utf-8") as f:
            f.write("\n## 3. A new entry\n\nbody\n")
        run("git", "commit", "-q", "-am", "append an entry")
        cwd = os.getcwd()
        try:
            os.chdir(directory)
            unquoted, _ = compare(base)
            if unquoted is None:
                print("entry history: FAILED: the self-test could not read its own base commit")
                failures += 1
            elif len(unquoted) == 1:
                print("entry history: a two-commit edit is refused when the base is the cut's parent")
            else:
                print("entry history: FAILED: the two-commit edit gave %d unquoted line(s), not 1" % len(unquoted))
                failures += 1
            # The third case: a base that is HEAD itself. That is what `origin/main` resolves to in CI, and the guard has
            # to refuse it rather than let the row report the record unchanged.
            head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=directory, capture_output=True, text=True, check=True).stdout.strip()
            problem = entry_base_module().guard(head)
            if problem and "is the commit being checked" in problem:
                print("entry history: a base that is HEAD is refused, which is the case CI would otherwise report as unchanged")
            else:
                print("entry history: FAILED: a base that is HEAD was not refused: %r" % (problem,))
                failures += 1
            unquoted_one, _ = compare(edit)
            if unquoted_one == []:
                print("entry history: and it is invisible to a check whose base is the previous commit, which is the defect this row now refuses")
            else:
                print("entry history: FAILED: the one-commit base saw %d line(s), so the self-test does not show the defect" % len(unquoted_one or []))
                failures += 1
        finally:
            os.chdir(cwd)
    if failures:
        print("entry history: %d case(s) failed" % failures)
        return 1
    print("entry history: the check is against the cut's own base, and a two-commit edit is refused where a one-commit check saw nothing")
    return 0


def main():
    args = sys.argv[1:]
    if "--self-test" in args:
        return self_test()
    explicit = None
    if "--base" in args:
        explicit = args[args.index("--base") + 1]
    shared = entry_base_module()
    base, how = shared.resolve(explicit)
    if not base:
        print("entry history: FAILED: %s" % how)
        return 1
    problem = shared.guard(base)
    if problem:
        print("entry history: FAILED: %s" % problem)
        return 1
    unquoted, above = compare(base)
    if unquoted is None:
        print("entry history: FAILED: %s does not resolve to a commit holding docs/DECISIONS.md, so this row cannot see what changed above the newest block" % base)
        return 1
    if not unquoted and not above:
        print("entry history: the entries are unchanged from %s (%s, %s commit(s) before HEAD), so nothing above the newest block moved" % (base[:12], how, shared.distance(base)))
        return 0
    exempt_from = newest_start(old) + 1
    matcher = difflib.SequenceMatcher(a=old, b=new, autojunk=False)
    added = set()
    removed = []
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag in ("insert", "replace"):
            added.update(new[j1:j2])
        if tag in ("delete", "replace"):
            removed.extend((i + 1, old[i]) for i in range(i1, i2))
    # A line counts as quoted when it appears as a line of the new entries, or inside one of them: the convention is to
    # quote the old sentence and state the replacement, and a quote inside a paragraph is the same act.
    # `exempt_from` is the first line of the newest block in the old file, so the lines this row is about are the ones
    # BELOW that number: everything above the newest block. The first version had this the other way round and reported
    # "0 line(s) changed" for every tree, which is the defect this row exists to catch, one level up.
    unquoted = [(n, text) for n, text in removed
                if n < exempt_from and not any(text.strip() and text.strip() in line for line in added)]
    if unquoted:
        # What this row compares is the base commit's `docs/DECISIONS.md` against the working file, so it cannot know
        # whether an entry was pushed: the sentence says what was checked (docs/DECISIONS.md entry 703).
        print("entry history: FAILED: %d line(s) above the newest entry block changed and the new entries do not quote "
              "them, so an entry above the newest block was edited without saying so" % len(unquoted))
        for n, text in unquoted[:10]:
            print("entry history:   line %d was: %s" % (n, text[:140]))
        return 1
    print("entry history: %d line(s) above the newest entry block changed since %s (%s, %s commit(s) before HEAD), and every one is quoted by the new entries" % (above, base[:12], how, shared.distance(base)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
