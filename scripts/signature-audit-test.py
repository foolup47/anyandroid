#!/usr/bin/env python3
"""Tests for the comparison logic in scripts/signature-audit.py.

The audit's javap half needs the framework jar; its comparison half does not, so this pins the
comparison with injected deviation lists: a baseline entry that is no longer a deviation must be
reported as FIXED, named, and must not fail the run. Run by CI after the audit itself.

  scripts/signature-audit-test.py
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
AUDIT = os.path.join(HERE, "signature-audit.py")

CURRENT = [
    "android.view.View#getParent -> return android.view.ViewGroup, framework returns android.view.ViewParent",
    "android.widget.Button#android.widget.Button -> parameters (I), framework (android.content.Context)",
]
GONE = "android.content.Context#getResources -> return java.lang.Object, framework returns android.content.res.Resources"


def run(deviations, baseline):
    work = tempfile.mkdtemp(prefix="signature-audit-test-")
    dev = os.path.join(work, "deviations.txt")
    base = os.path.join(work, "baseline.txt")
    with open(dev, "w") as f:
        f.write("\n".join(deviations) + "\n")
    with open(base, "w") as f:
        f.write("\n".join(baseline) + "\n")
    r = subprocess.run([sys.executable, AUDIT, "--deviations-file", dev, "--baseline", base],
                       capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def check(name, cond, detail=""):
    if cond:
        print("ok   " + name)
        return 0
    print("FAIL " + name + ("\n" + detail if detail else ""))
    return 1


def main():
    fails = 0

    code, out = run(CURRENT, CURRENT)
    fails += check("baseline matches: exit 0", code == 0, out)
    fails += check("baseline matches: says no new deviations",
                   "no new deviations" in out, out)

    # The case that matters: a baseline entry that is no longer a deviation must be named as FIXED
    # and must not fail the run.
    code, out = run(CURRENT, CURRENT + [GONE])
    fails += check("stale baseline entry: exit 0", code == 0, out)
    fails += check("stale baseline entry: prints FIXED", "FIXED" in out, out)
    fails += check("stale baseline entry: names the entry", "getResources" in out, out)

    # And a deviation that is not in the baseline must still fail.
    code, out = run(CURRENT + [GONE], CURRENT)
    fails += check("new deviation: exit 1", code == 1, out)
    fails += check("new deviation: names it", "getResources" in out, out)

    if fails:
        print(str(fails) + " check(s) failed")
        return 1
    print("signature-audit comparison logic ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
