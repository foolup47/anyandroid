#!/usr/bin/env python3
"""No Python script in this tree starts a shell it did not resolve the way the job was started.

The defect this exists for (docs/DECISIONS.md entry 812): `row-record-gate-split.py` shelled out to a bare `bash` for one call
and through the shared helper for the other. On the Windows runner a bare `bash` resolves through PATH to
`C:\\Windows\\System32\\bash.exe`, the WSL launcher, which has no distribution there: it exits without running the script and
its stdout arrives as UTF-16LE. 809 fixed the call site it knew about and left the other, and the next row written the same
night made the same mistake again - so the fix is not another call site, it is a row that reads the tree for the shape.

What it reads: every `scripts/*.py` for a spawn whose first argument is the literal `bash`, and for a shell string handed to a
spawn that begins with `bash `. Both are the same defect - the interpreter is PATH's rather than the job's. The two files that
legitimately carry the word are named below: this row, whose own pattern is the string it searches for, and
`scripts/bash_interp.py`, which is where the resolution lives.

The detector is checked before the tree is: four sample lines it must call correctly - a bare `bash` as the first element of a
spawn's list, a spawn through the shared helper, a shell string that starts with `bash`, and a shell string that starts with
`python3` - so a pattern that has stopped matching, or one that has grown broad enough to catch the helper, is a red here
rather than a green pass with no subject. And a run that read no files is a red for the same reason: the row's subject is the
tree, so a tree it could not read has not been checked.
"""
import glob
import os
import re
import sys

BARE_LIST = re.compile(r"\[\s*[\"']bash[\"']")
BARE_SHELL = re.compile(r"(?:run|check_output|Popen|call)\(\s*[\"']bash\s")
SKIP = {"row-bare-bash.py", "bash_interp.py"}

SAMPLES = [
    ('subprocess.run(["bash", "scripts/gate.sh", "--count"])', True, "a bare bash as the first element of a spawn's list"),
    ('subprocess.run([bash_interpreter("row"), "scripts/gate.sh"])', False, "a spawn through the shared helper"),
    ('run("bash scripts/gate.sh --rows 1:33")', True, "a shell string that starts with bash"),
    ('run("python3 scripts/gate.sh --count")', False, "a shell string that starts nothing bare"),
]


def detected(text):
    return bool(BARE_LIST.search(text) or BARE_SHELL.search(text))


def main():
    for text, want, what in SAMPLES:
        if detected(text) != want:
            print("bare bash: FAILED: the detector says %s for %s, so the check cannot fail for the reason it names"
                  % ("bare" if detected(text) else "clean", what))
            return 1
    here = os.path.dirname(os.path.abspath(__file__))
    files = sorted(glob.glob(os.path.join(here, "*.py")))
    found = []
    for path in files:
        if os.path.basename(path) in SKIP:
            continue
        for number, line in enumerate(open(path, encoding="utf-8", errors="replace"), 1):
            if detected(line):
                found.append("%s:%d: %s" % (os.path.basename(path), number, line.strip()[:120]))
    read = [path for path in files if os.path.basename(path) not in SKIP]
    if not read:
        print("bare bash: FAILED: no Python script was read from %s, so this row checked nothing" % here)
        return 1
    if found:
        print("bare bash: FAILED: %d spawn(s) start a bash this job did not choose, so on the Windows runner they start the "
              "WSL launcher instead of Git Bash:" % len(found))
        for line in found:
            print("  " + line)
        return 1
    print("bare bash: %d python script(s) read, and every spawn in them starts the bash the job was started with, through "
          "scripts/bash_interp.py" % len(read))
    return 0


if __name__ == "__main__":
    sys.exit(main())
