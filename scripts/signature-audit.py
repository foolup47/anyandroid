#!/usr/bin/env python3
"""Compare the signatures our framework shim declares with the real android.jar.

The dex resolves a member by exact name and descriptor, so a member we declare with a looser type
than the framework (Context.getResources() returning Object instead of Resources) is a wall an app
hits as "unresolved method", in whatever order apps touch it. This audit finds them up front.

  scripts/signature-audit.py [--classes DIR]

It compiles tests/java-lib/src to a temporary directory (or reuses --classes), reads both sides with
javap from the JDK's jdeps module, and compares name, parameter types and return type per class.

Output:
  * SIGNATURE DEVIATIONS - the framework has a member of this name and ours has a different
    descriptor. Each is a wall for an app that calls it.
  * ONLY OURS - helpers we added that the framework does not declare (attach, performCreate,
    viewHandle, ...). Harmless: no app can call what the framework does not declare.
  * MISSING CLASS - classes we implement that android-34.jar does not have.
"""
import os
import subprocess
import sys
import tempfile

JAVAP = ["java", "-m", "jdk.jdeps/com.sun.tools.javap.Main", "-s", "-p", "-cp"]
FW = "target/tools/android-34.jar"
CLASSES = """android.app.Activity android.content.Context android.content.ContextWrapper
android.content.Intent android.content.SharedPreferences android.content.SharedPreferences$Editor
android.content.SharedPreferences$OnSharedPreferenceChangeListener android.os.Bundle android.os.Handler
android.os.Handler$Callback android.os.Looper android.os.Message android.os.MessageQueue
android.os.SystemClock android.preference.PreferenceManager android.util.AndroidRuntimeException
android.util.SuperNotCalledException android.view.ContextThemeWrapper android.view.MotionEvent
android.view.View android.view.View$OnClickListener android.view.View$OnTouchListener android.view.ViewGroup
android.widget.Button android.widget.LinearLayout android.widget.TextView""".split()


def members(cp, cls):
    r = subprocess.run(JAVAP + [cp, cls], capture_output=True, text=True)
    if r.returncode != 0:
        return None
    out, prev, ms = r.stdout.splitlines(), "", []
    for line in out:
        s = line.strip()
        if s.startswith("descriptor:") and "(" in prev:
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
                       capture_output=True, text=True)
    if r.returncode != 0:
        sys.stderr.write(r.stdout + r.stderr)
        sys.exit(1)
    return classes


def ensure_framework_jar():
    """android-34.jar is fetched the same way scripts/make-res-fixture.sh fetches it."""
    if os.path.exists(FW):
        return
    t = os.path.dirname(FW)
    os.makedirs(t, exist_ok=True)
    subprocess.run(["curl", "-fsSL", "-o", os.path.join(t, "plat.zip"),
                    "https://dl.google.com/android/repository/platform-34-ext7_r02.zip"], check=True)
    subprocess.run(["unzip", "-o", "-q", "-j", os.path.join(t, "plat.zip"),
                    "android-34/android.jar", "-d", t], check=True)
    os.replace(os.path.join(t, "android.jar"), FW)


def main():
    ensure_framework_jar()
    ours_dir = FW_OURS
    deviations, only_ours, missing = [], [], []
    for cls in CLASSES:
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
    print("classes audited:", len(CLASSES))
    print("SIGNATURE DEVIATIONS:", len(deviations))
    for cls, n, why in deviations:
        print("   ", cls + "#" + n, "->", why)
    print("ONLY OURS:", len(only_ours), "(helpers the framework does not declare)")
    print("MISSING CLASS:", len(missing), ", ".join(missing) if missing else "")
    return 1 if deviations else 0


if __name__ == "__main__":
    FW_OURS = sys.argv[sys.argv.index("--classes") + 1] if "--classes" in sys.argv else compile_sources()
    sys.exit(main())
