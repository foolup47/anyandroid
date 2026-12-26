#!/usr/bin/env python3
"""One resolution of the bash a record row should run, so no row has to invent its own.

The defect this exists for (docs/DECISIONS.md entry 809): a row that shelled out from Python to a bare `bash` in the Windows
job did not get Git Bash. PATH resolved `bash` to `C:\Windows\System32\bash.exe`, the WSL launcher, which has no distribution
on that runner: it exits without running the script and its stdout arrives as UTF-16LE. The first fix resolved the interpreter
inside one row and left the next row to do the same - and the next row, written the same night, shelled out to a bare `bash`
again and failed open on exactly the host it was written for. So the resolution is one function, imported by both, and the
refusal tests the resolved target rather than the name it was found under (docs/DECISIONS.md entry 809).

The order is the job's own: `BASH`, then `EXEPATH`'s `bin` and `usr/bin` - what Git Bash exports to the process it starts -
then the two standard install paths, then PATH. A candidate that exists is taken; the PATH result is resolved with
`os.path.realpath` before it is accepted, because a PATH entry named `bash` without the extension can be a link to the
launcher, and comparing basenames would run it.
"""
import os
import shutil


def bash_interpreter(label="a record row"):
    """The bash to run, or a SystemExit that names what was found instead."""
    named = os.environ.get("BASH")
    if named and os.path.exists(named):
        return named
    exepath = os.environ.get("EXEPATH")
    candidates = []
    if exepath:
        candidates += [os.path.join(exepath, "bin", "bash.exe"), os.path.join(exepath, "usr", "bin", "bash.exe")]
    candidates += [r"C:\Program Files\Git\bin\bash.exe", r"C:\Program Files\Git\usr\bin\bash.exe"]
    for candidate in candidates:
        if os.path.exists(candidate):
            return candidate
    found = shutil.which("bash") or "bash"
    target = os.path.realpath(found)
    if "system32" in target.lower().replace("\\", "/"):
        raise SystemExit(
            "%s: bash resolves to %s, which is %s - the WSL launcher, which runs nothing in this job; set BASH to Git "
            "Bash's bash.exe" % (label, found, target)
        )
    return found
