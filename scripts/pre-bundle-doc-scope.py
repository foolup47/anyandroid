#!/usr/bin/env python3
"""Every line a cut removes from the decision record must be inside the newest entry.

Why: a cut appends an entry and touches nothing older. A blank line added or removed inside an old entry is invisible to every
row - it changes no number, no block and no fence - and it is still an edit to a record the cut does not own. Entry 923's
first push carried one at line 8753 of entry 741 and nothing caught it; the verifier found it by reading the diff
(docs/DECISIONS.md entry 923).

usage: pre-bundle-doc-scope.py <base>
"""
import re
import subprocess
import sys


def main() -> int:
    base = sys.argv[1] if len(sys.argv) > 1 else "origin/main"
    diff = subprocess.run(["git", "diff", "-U0", base, "--", "docs/DECISIONS.md"],
                          capture_output=True, text=True, check=True).stdout
    base_text = subprocess.run(["git", "show", "%s:docs/DECISIONS.md" % base],
                               capture_output=True, text=True, check=True).stdout
    starts = [m.start() for m in re.finditer(r"(?m)^## \d+\.", base_text)]
    if not starts:
        print("pre-bundle doc scope: FAILED: the base record holds no entry heading")
        return 1
    newest_start_line = base_text[:starts[-1]].count("\n") + 1
    bad = []
    for hunk in re.finditer(r"(?m)^@@ -(\d+)(?:,(\d+))? \+\d+(?:,\d+)? @@", diff):
        old_start = int(hunk.group(1))
        old_count = int(hunk.group(2) or 1)
        if old_start + old_count <= newest_start_line:
            bad.append((old_start, old_count))
    if bad:
        for start, count in bad:
            print("pre-bundle doc scope: FAILED: the diff changes line(s) at old line %d, before the newest entry starts at "
                  "%d - a cut appends and does not edit an older entry, and an added or removed blank line there is invisible "
                  "to every row" % (start, newest_start_line))
        return 1
    print("pre-bundle doc scope: every changed line sits inside the newest entry")
    return 0


if __name__ == "__main__":
    sys.exit(main())
