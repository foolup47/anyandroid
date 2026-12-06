#!/usr/bin/env bash
# Run the target app's first screen on the pinned APK and report where it stops. This is the check to
# run before claiming any UI milestone, and it is the same script CI runs:
#   scripts/editor-first-screen.sh [extra run-activity arguments...]
#   ANYANDROID_BIN     the binary to run (default target/debug/anyandroid).
#   ANYANDROID_BUILD   what the caller knows about how that binary was built, as a sentence. The script
#                      prints it as "build (stated by the caller)" and does not check it. CI sets it
#                      from the step that built the binary into its own target directory, so the
#                      configuration is established by construction, not read out of an error message.
# The script itself never names a cause for a failure: it prints the binary, the stated build, the
# exit status and the last error line, and nothing it did not measure (docs/DECISIONS.md entry 36).
#
# Exits 0 when create, start and resume return and no message is left to run. This path never closes the
# activity, so pause, stop and destroy are NOT run: 0 is not "ran to completion" (docs/DECISIONS.md entry 48).
# On failure it prints the exact error sentence and
# exits with the run's status, so it cannot pass by printing nothing. The APK is fetched, verified
# against its sha256 and never committed.
#
# Why this exists: the local binary and the CI binary are the same code, so a screen that cannot open
# fails here in about two seconds. It did not exist, and a whole class missing from the inflation path
# survived a green suite and a red CI run (docs/DECISIONS.md).
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${ANYANDROID_BIN:-target/debug/anyandroid}
[ -x "$BIN" ] || {
  echo "editor-first-screen: no binary at $BIN (cargo build -p anyandroid-cli)" >&2
  exit 1
}
APK=$(bash scripts/editor-apk.sh)
WORK=target/editor
mkdir -p "$WORK"
python3 - "$APK" "$WORK/classes.dex" <<'PY'
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as z:
    open(sys.argv[2], "wb").write(z.read("classes.dex"))
PY
status=0
"$BIN" run-activity "$@" --apk "$APK" --package org.billthefarmer.editor \
  "$WORK/classes.dex" 'Lorg/billthefarmer/editor/Editor;' >"$WORK/first-screen.log" 2>&1 || status=$?
last=$(grep -E 'vm error|^error:|Exception' "$WORK/first-screen.log" | tail -1 || true)
echo "==================== editor first screen ===================="
echo "binary: $BIN"
echo "apk: $APK (sha256 verified)"
echo "build (stated by the caller): ${ANYANDROID_BUILD:-not stated}"
echo "exit status: $status (0 means create, start and resume returned and nothing was left to run; pause, stop and destroy are not run on this path)"
echo "launch: $(grep -E '^launch: ' "$WORK/first-screen.log" | head -1 | sed 's/^launch: //' || true)"
echo "last error: ${last:-none}"
thrown=$(grep -E '^    at ' "$WORK/first-screen.log" | sed 's/^    at //' | head -12 | paste -sd ';' - || true)
if [ -z "$thrown" ]; then case "$last" in "") thrown="none (no error)";; *uncaught*) thrown="no frames recorded (record unavailable: an uncaught exception with no frame lines in the log)";; *) thrown="no frames recorded (not an exception)";; esac; fi
echo "thrown at (innermost first): $thrown"
echo "frames: $(grep -oE 'frames: [0-9]+' "$WORK/first-screen.log" | tail -1 || echo 'none')"
echo "output lines: $(wc -l <"$WORK/first-screen.log")"
echo "log: $WORK/first-screen.log"
echo "==========================================================="
if [ "$status" -ne 0 ]; then
  echo "editor-first-screen: the first screen did not open: ${last:-no error line, see the log}" >&2
  exit "$status"
fi
