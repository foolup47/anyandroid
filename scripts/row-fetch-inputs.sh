#!/usr/bin/env bash
# Every script that reads a fetched input fetches and verifies it itself (docs/DECISIONS.md entry 307).
#
# The defect this guards against, three times in one day: a row reads `target/tools/r8-8.3.37.jar` or the pinned APK
# and assumes some earlier row put it there. That passes locally and on a warm cache, and fails on the runner CI
# gives us, which has no cache at all. A list of "rows I remembered to fix" is not a guard, so this row reads the
# scripts and checks the property: a script that names one of these inputs has to call the script that fetches it.
#
# It prints every script it checked and every script it excused, so the gap between the rule and the row stays visible.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

python3 - <<'PY'
import glob, os, re, sys

# The fetched inputs, the script that fetches each, and the file that is allowed to be the fetcher.
INPUTS = [
    ("target/tools/r8-", "scripts/fetch-r8.sh", "scripts/fetch-r8.sh"),
    ("org.dolphinemu.dolphinemu_42460.apk", "scripts/android-object.sh", "scripts/android-object.sh"),
    ("target/editor-198.apk", "scripts/editor-apk.sh", "scripts/editor-apk.sh"),
]

# A script can also reach the jar through the variable the fetcher sets, without ever naming the path.
USES_JAR = ("$R8_JAR", "r8-$R8_VERSION.jar")

bad = []
checked = 0
excused = []
for path in sorted(glob.glob("scripts/*.sh")):
    text = open(path).read()
    for needle, fetcher, owner in INPUTS:
        if needle not in text:
            continue
        if path == owner:
            excused.append(f"{os.path.basename(path)} is the fetcher for {needle}")
            continue
        if path == "scripts/row-fetch-inputs.sh":
            excused.append("row-fetch-inputs.sh names every input because it is the guard for all of them")
            continue
        # A mention in a comment is not a read, and neither is a removal: only a line that reads counts.
        reads = [
            l
            for l in text.split("\n")
            if needle in l
            and not l.lstrip().startswith("#")
            and not l.lstrip().startswith("rm ")
        ]
        if not reads:
            continue
        checked += 1
        if fetcher not in text:
            bad.append((os.path.basename(path), needle, fetcher, reads[0].strip()))
        else:
            print(f"fetch-inputs: {os.path.basename(path)} names {needle} and calls {fetcher}")

for path in sorted(glob.glob("scripts/*.sh")):
    text = open(path).read()
    if path in ("scripts/fetch-r8.sh", "scripts/row-fetch-inputs.sh"):
        continue
    lines = [l for l in text.split("\n") if not l.lstrip().startswith("#")]
    if any(u in l for l in lines for u in USES_JAR) and "scripts/fetch-r8.sh" not in text:
        checked += 1
        first = next(l.strip() for l in lines if any(u in l for u in USES_JAR))
        bad.append((os.path.basename(path), "$R8_JAR", "scripts/fetch-r8.sh", first))
    elif any(u in l for l in lines for u in USES_JAR):
        checked += 1
        print(f"fetch-inputs: {os.path.basename(path)} uses the jar and calls scripts/fetch-r8.sh")

print(f"fetch-inputs: {checked} script/input pair(s) checked, {len(bad)} that read an input without fetching it")
for name, needle, fetcher, line in bad:
    print(f"fetch-inputs: {name} reads {needle} and never calls {fetcher}: {line}")
for line in excused:
    print(f"fetch-inputs: excused: {line}")
sys.exit(1 if bad else 0)
PY
