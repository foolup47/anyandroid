#!/usr/bin/env python3
"""Compare the signatures our framework shim declares with the real android.jar.

The dex resolves a member by exact name and descriptor, so a member we declare with a looser type
than the framework (Context.getResources() returning Object instead of Resources) is a wall an app
hits as "unresolved method", in whatever order apps touch it. This audit finds them up front.

  scripts/signature-audit.py [--classes DIR]

It compiles tests/java-lib/src to a temporary directory (or reuses --classes), reads both sides with
javap from the JDK's jdeps module, and compares name, parameter types and return type per class.
Only public and protected members are compared: those are the ones app bytecode can resolve, and a
private member is not part of the surface an app can hit.

Output:
  * SIGNATURE DEVIATIONS - the framework has a member of this name and ours has a different
    descriptor. Each is a wall for an app that calls it.
  * ONLY OURS - helpers we added that the framework does not declare (attach, performCreate,
    viewHandle, ...). Harmless: no app can call what the framework does not declare.
  * MISSING CLASS - classes we implement that android-34.jar does not have.
"""
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

JAVAP = ["java", "-m", "jdk.jdeps/com.sun.tools.javap.Main", "-s", "-p", "-cp"]
FW = "target/tools/android-34.jar"
BASELINE = "scripts/signature-audit.baseline"
TABLE = "crates/ui/src/view_kinds.rs"
BASE_CLASSES = """android.app.ActionBar android.app.Activity android.content.Context android.content.ContextWrapper
android.content.Intent android.content.SharedPreferences android.content.SharedPreferences$Editor
android.content.SharedPreferences$OnSharedPreferenceChangeListener android.os.Bundle android.os.Handler
android.os.Handler$Callback android.os.Looper android.os.Message android.os.MessageQueue
android.os.SystemClock android.preference.PreferenceManager android.util.AndroidRuntimeException
android.util.SuperNotCalledException android.view.ContextThemeWrapper android.view.MotionEvent
android.view.View android.view.View$OnClickListener android.view.View$OnTouchListener android.view.ViewGroup
android.widget.Button android.widget.LinearLayout android.widget.TextView
android.graphics.Typeface android.text.Editable""".split()


def table_classes():
    """The classes a node can be wrapped in, read from the one view-class table.

    Coverage follows the surface: every class the shim wraps an inflated node in is part of the ABI
    app bytecode sees, so every one of them is audited. Deriving the list here instead of keeping a
    second hand-written list is the point: a hand-kept list that falls behind is exactly the defect
    that cost bundle m5ac (docs/DECISIONS.md entry 26), where a class existed on the create path and
    was missing from the inflation path while every gate stayed green.

    A table that cannot be read, that parses to no rows, or that parses to fewer rows than it
    declares is a failure that names the reason. It never becomes a shorter audit that passes.
    """
    try:
        with open(TABLE, encoding="utf-8") as f:
            text = f.read()
    except OSError as e:
        sys.stderr.write("signature-audit: cannot read " + TABLE + ": " + str(e) + "\n")
        sys.stderr.write("signature-audit: FAILING (the audit list is derived from it)\n")
        sys.exit(2)
    rows = re.findall(r'java:\s*"([A-Za-z0-9_.]+)"', text)
    declared = len(re.findall(r"ViewClass\s*\{\s*kind:", text))
    if not rows:
        sys.stderr.write("signature-audit: no view classes parsed from " + TABLE + "\n")
        sys.stderr.write("signature-audit: FAILING (a gate that cannot run must not pass)\n")
        sys.exit(2)
    if len(rows) != declared:
        sys.stderr.write(
            "signature-audit: " + TABLE + " declares " + str(declared) + " rows, "
            + str(len(rows)) + " parsed\n")
        sys.stderr.write("signature-audit: FAILING rather than auditing a subset\n")
        sys.exit(2)
    return rows


CLASSES = BASE_CLASSES + [c for c in table_classes() if c not in BASE_CLASSES]


def members(cp, cls):
    r = subprocess.run(JAVAP + [cp, cls], capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        return None
    out, prev, ms = r.stdout.splitlines(), "", []
    for line in out:
        s = line.strip()
        if s.startswith("descriptor:") and "(" in prev:
            # Public and protected only: app bytecode resolves a member it can reach, and a private
            # member of another class is not reachable at all. Comparing the private ones reported
            # deviations no app can hit - a value type needs a private constructor taking its fields,
            # which the framework's private constructor cannot have (docs/DECISIONS.md entry 33).
            if prev.split()[0] in ("public", "protected"):
                ms.append((prev.split("(")[0].split()[-1], s.split(":", 1)[1].strip()))
        prev = s
    return ms


def params(d):
    inner, out, i = d[d.index("(") + 1:d.index(")")], [], 0
    while i < len(inner):
        j = i
        while inner[j] == "[":
            j += 1
        if inner[j] == "L":
            j = inner.index(";", j)
        out.append(inner[i:j + 1])
        i = j + 1
    return tuple(out)


def ret(d):
    return d[d.index(")") + 1:]


def short(t):
    if t.startswith("["):
        return short(t[1:]) + "[]"
    if t.startswith("L") and t.endswith(";"):
        return t[1:-1].replace("/", ".")
    return t


def compile_sources():
    work = tempfile.mkdtemp(prefix="anyandroid-signature-audit-")
    classes = os.path.join(work, "classes")
    os.makedirs(classes)
    srcs = [os.path.join(r, f) for r, _, fs in os.walk("tests/java-lib/src")
            for f in fs if f.endswith(".java")]
    has_javac = subprocess.run(["sh", "-c", "command -v javac"], capture_output=True).returncode == 0
    javac = ["javac"] if has_javac else ["java", "-m", "jdk.compiler/com.sun.tools.javac.Main"]
    r = subprocess.run(javac + ["--patch-module", "java.base=tests/java-lib/src", "-source", "11",
                                "-target", "11", "-nowarn", "-d", classes] + srcs,
                       capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        sys.stderr.write(r.stdout + r.stderr)
        sys.exit(1)
    return classes


def ensure_framework_jar():
    """Fetch android-34.jar the way scripts/make-res-fixture.sh does, with a retry.

    A missing jar must fail the run, never pass quietly: without the framework side there is
    nothing to compare against, so an audit that "succeeds" would be a gate that cannot run.
    """
    if os.path.exists(FW):
        return
    t = os.path.dirname(FW)
    os.makedirs(t, exist_ok=True)
    url = "https://dl.google.com/android/repository/platform-34-ext7_r02.zip"
    zip_path = os.path.join(t, "plat.zip")
    last = None
    for attempt in range(3):
        try:
            with urllib.request.urlopen(url, timeout=120) as r, open(zip_path, "wb") as f:
                f.write(r.read())
            with zipfile.ZipFile(zip_path) as z:
                # ZipFile.open takes name, mode and pwd; the bytes are decoded here rather than asked of a method that
                # has no encoding argument (docs/DECISIONS.md entry 648).
                with z.open("android-34/android.jar") as src, open(FW + ".tmp", "wb") as dst:
                    dst.write(src.read())
            os.replace(FW + ".tmp", FW)
            os.remove(zip_path)
            return
        except Exception as e:  # network blip, proxy, DNS: retry, then fail loudly
            last = e
            time.sleep(5 * (attempt + 1))
    sys.stderr.write("signature-audit: could not fetch " + url + " after 3 attempts: " + str(last) + "\n")
    sys.stderr.write("signature-audit: FAILING (a gate that cannot run must not pass)\n")
    sys.exit(2)


def deviations_from_file(path):
    """Read a deviation list produced earlier (one "class#member -> detail" per line)."""
    with open(path, encoding="utf-8") as f:
        return [l.strip() for l in f if l.strip() and not l.startswith("#")]


def main():
    ours_dir = FW_OURS if "--deviations-file" not in sys.argv else None
    deviations, only_ours, missing = [], [], []
    if ours_dir is not None:
        ensure_framework_jar()
    for cls in (CLASSES if ours_dir is not None else []):
        ours, fw = members(ours_dir, cls), members(FW, cls)
        if fw is None:
            missing.append(cls)
            continue
        by_name = {}
        for n, d in fw:
            by_name.setdefault(n, []).append(d)
        for n, d in ours:
            cands = by_name.get(n)
            if cands is None:
                only_ours.append((cls, n, d))
                continue
            if d in cands:
                continue
            same_params = [c for c in cands if params(c) == params(d)]
            if same_params:
                deviations.append((cls, n, "return " + short(ret(d)) + ", framework returns "
                                   + short(ret(same_params[0]))))
            elif [c for c in cands if len(params(c)) == len(params(d))]:
                c = [c for c in cands if len(params(c)) == len(params(d))][0]
                deviations.append((cls, n, "parameters (" + ", ".join(short(x) for x in params(d))
                                   + "), framework (" + ", ".join(short(x) for x in params(c)) + ")"))
            else:
                deviations.append((cls, n, "arity " + str(len(params(d))) + ", framework "
                                   + str(len(params(cands[0])))))
    lines = [cls + "#" + n + " -> " + why for cls, n, why in deviations]
    if "--deviations-file" in sys.argv:
        lines = deviations_from_file(sys.argv[sys.argv.index("--deviations-file") + 1])
    print("classes audited:", len(CLASSES), "(" + str(len(table_classes())) + " from " + TABLE + ")")
    print("SIGNATURE DEVIATIONS:", len(deviations))
    for line in lines:
        print("   ", line)
    print("ONLY OURS:", len(only_ours), "(helpers the framework does not declare)")
    print("MISSING CLASS:", len(missing), ", ".join(missing) if missing else "")

    if "--update-baseline" in sys.argv:
        with open(baseline, "w", encoding="utf-8", newline="\n") as f:
            f.write("# Known framework signature deviations, one per line.\n")
            f.write("# A deviation that is not listed here fails the audit; a listed one that is gone\n")
            f.write("# is reported so the list can shrink. Refresh with: signature-audit.py --update-baseline\n")
            for line in lines:
                f.write(line + "\n")
        print("baseline written:", BASELINE, len(lines), "entries")
        return 0

    baseline = sys.argv[sys.argv.index("--baseline") + 1] if "--baseline" in sys.argv else BASELINE
    known = set()
    if os.path.exists(baseline):
        with open(baseline, encoding="utf-8") as f:
            known = {l.strip() for l in f if l.strip() and not l.startswith("#")}
    new = [l for l in lines if l not in known]
    fixed = sorted(known - set(lines))
    if fixed:
        print("FIXED since the baseline (remove these from", baseline + "):")
        for line in fixed:
            print("   ", line)
    if new:
        print("NEW DEVIATIONS (fail):", len(new))
        for line in new:
            print("   ", line)
        print("Fix the signature, or refresh the baseline if the deviation is deliberate.")
        return 1
    print("no new deviations: all", len(lines), "are in the baseline")
    return 0


if __name__ == "__main__":
    FW_OURS = sys.argv[sys.argv.index("--classes") + 1] if "--classes" in sys.argv else compile_sources()
    sys.exit(main())
