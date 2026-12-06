#!/usr/bin/env bash
# Run the target app's first screen on the pinned APK and report where it stops. This is the check to
# run before claiming any UI milestone, and it is the same script CI runs:
#   scripts/editor-first-screen.sh [extra run-activity arguments...]
#   ANYANDROID_BIN   the binary to run (default target/debug/anyandroid). It has to be built with
#                    --features render: the host only gives an activity a view tree in that build, and
#                    without it the run stops at setContentView with "no window is attached", which is
#                    a sentence about the build and not about the app (docs/DECISIONS.md entry 34).
#
# Exits 0 only when the activity runs to completion. On failure it prints the exact error sentence and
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
# A run that stops at "no window is attached" has not measured the app: the host creates a view tree
# only in a build with the `render` feature (crates/cli/src/main.rs sets vm.ui under
# #[cfg(feature = "render")] when --apk is given). Name that cause here, because the sentence reads
# like an app wall and it is not one: it cost a CI run that looked like the app failing.
config=""
if grep -q 'no window is attached' "$WORK/first-screen.log" 2>/dev/null; then
  config="this binary has no view tree (built without --features render), so the app stopped at setContentView; build with 'cargo build -p anyandroid-cli --features render'. A configuration failure, not a wall in the app."
fi
echo "==================== editor first screen ===================="
echo "binary: $BIN"
echo "apk: $APK (sha256 verified)"
[ -z "$config" ] || echo "configuration: $config"
echo "exit status: $status (0 means the activity ran to completion)"
echo "last error: ${last:-none}"
echo "frames: $(grep -oE 'frames: [0-9]+' "$WORK/first-screen.log" | tail -1 || echo 'none')"
echo "output lines: $(wc -l <"$WORK/first-screen.log")"
echo "log: $WORK/first-screen.log"
echo "==========================================================="
if [ "$status" -ne 0 ]; then
  echo "editor-first-screen: the first screen did not open: ${last:-no error line, see the log}" >&2
  [ -z "$config" ] || echo "editor-first-screen: configuration cause: $config" >&2
  exit "$status"
fi
