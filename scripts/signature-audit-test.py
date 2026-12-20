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
    with open(dev, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(deviations) + "\n")
    with open(base, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(baseline) + "\n")
    r = subprocess.run([sys.executable, AUDIT, "--deviations-file", dev, "--baseline", base],
                       capture_output=True, text=True, encoding="utf-8")
    return r.returncode, r.stdout + r.stderr


def check(name, cond, detail=""):
    if cond:
        print("ok   " + name)
        return 0
    print("FAIL " + name + ("\n" + detail if detail else ""))
    return 1


def visibility_case():
    """Only the members app bytecode can resolve are compared.

    A private member is not reachable from another class, so a private constructor with a different
    descriptor than the framework's is not a wall: the Typeface value type needs one taking its
    family and style, and reporting it as a deviation would have meant a baseline line for something
    no app can call. The filter lives in members(); this pins it against a real javap run.
    """
    import importlib.util

    sys.dont_write_bytecode = True
    work = tempfile.mkdtemp(prefix="signature-audit-visibility-")
    src = os.path.join(work, "Probe.java")
    with open(src, "w", encoding="utf-8", newline="\n") as f:
        f.write("public class Probe {\n"
                "    private Probe(String a, int b) {}\n"
                "    public void visible() {}\n"
                "    protected void guarded() {}\n"
                "}\n")
    has_javac = subprocess.run(["sh", "-c", "command -v javac"], capture_output=True).returncode == 0
    javac = ["javac"] if has_javac else ["java", "-m", "jdk.compiler/com.sun.tools.javac.Main"]
    r = subprocess.run(javac + ["-d", work, src], capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        return check("visibility: javac could not build the probe", False, r.stdout + r.stderr)
    spec = importlib.util.spec_from_file_location("signature_audit", AUDIT)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    names = sorted(n for n, _ in (mod.members(work, "Probe") or []))
    fails = 0
    fails += check("visibility: public member compared", "visible" in names, str(names))
    fails += check("visibility: protected member compared", "guarded" in names, str(names))
    fails += check("visibility: private constructor skipped", "Probe" not in names, str(names))
    return fails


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

    fails += visibility_case()

    if fails:
        print(str(fails) + " check(s) failed")
        return 1
    print("signature-audit comparison logic ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
