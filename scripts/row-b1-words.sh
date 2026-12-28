#!/usr/bin/env bash
# The B1 execution measure's probe: does the interpreter count the words it executes, and does it count them only when
# asked? (docs/DECISIONS.md entry 796.)
#
# The assertion is the shape, not the numbers. A row that asserted a percentage would change when the workload changed,
# and a row that quoted an elapsed or a total would red on a clock or on a host - the lesson of entry 731, applied before
# it bites. So: with --words there is a counts line, it carries both counts, the distinct count is not larger than the
# dynamic one, and the dynamic count is not zero; without --words there is no counts line at all, which is what proves the
# counter is off by default rather than merely unused. The numbers go on a tagged `record:` line that no entry quotes.
set -uo pipefail
cd "$(dirname "$0")/.."
failures=0
fail() { echo "b1 words: FAILED: $*" >&2; failures=$((failures + 1)); }

BIN=${BIN:-target/release/anyandroid}
# The binary is built here rather than skipped when it is absent. A guard that skips on something this row could build is
# indistinguishable from a guard that skips on a host that cannot, and this one has been quietly green in CI for that
# reason: gate-linux never built `target/release/anyandroid`, so the row reported "this row measured nothing" on every
# Linux pass while the job reported success. A build failure is a red, which is the honest outcome for a row that cannot
# measure (docs/DECISIONS.md entry 836).
if [ ! -x "$BIN" ]; then
  cargo build -q --release -p anyandroid-cli || {
    echo "b1 words: FAILED: the release binary this row measures did not build, and cargo's own words are above"
    exit 1
  }
  if [ ! -x "$BIN" ]; then
    echo "b1 words: FAILED: the build reported success and $BIN is still absent, so this row cannot measure anything"
    exit 1
  fi
fi
APK=${LUANTI_APK:-$HOME/.cache/a5/net.minetest.minetest_5180001.apk}
# The APK stays a skip, and the difference is the point: this row cannot build a pinned third-party app, so its absence is
# a host capability it does not have, while the binary above is a build it does. A guard that skips on what it could build
# is how this row stayed green without measuring (docs/DECISIONS.md entry 836).
[ -f "$APK" ] || { echo "b1 words: skipped: no pinned APK at $APK, and this row cannot build one, so it measured nothing"; exit 0; }
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
python3 - "$APK" "$WORK/classes.dex" <<'PY'
import sys, zipfile
zipfile.ZipFile(sys.argv[1]).extract('classes.dex', sys.argv[2].rsplit('/', 1)[0])
PY

run() { # run <log> [extra args...]
  local log=$1; shift
  "$BIN" run-activity "$@" --apk "$APK" --package net.minetest.minetest \
    "$WORK/classes.dex" 'Lnet/minetest/minetest/GameActivity;' >"$log" 2>&1
  return 0
}

run "$WORK/on.log" --words
run "$WORK/off.log"

on=$(grep -c '^words: ' "$WORK/on.log" || true)
off=$(grep -c '^words: ' "$WORK/off.log" || true)
[ "$on" = 1 ] || fail "a run with --words printed $on counts line(s), so the counter is not reporting"
[ "$off" = 0 ] || fail "a run without --words printed $off counts line(s), so the counter is not off by default"

line=$(grep '^words: ' "$WORK/on.log" | tail -1)
distinct=$(sed -n 's/.*distinct \([0-9]*\) word.*/\1/p' <<<"$line")
dynamic=$(sed -n 's/.*dynamic \([0-9]*\) exec.*/\1/p' <<<"$line")
[ -n "$distinct" ] || fail "the counts line has no distinct count: $line"
[ -n "$dynamic" ] || fail "the counts line has no dynamic count: $line"
if [ -n "$distinct" ] && [ -n "$dynamic" ]; then
  [ "$dynamic" -gt 0 ] || fail "the run executed nothing, so a zero here is the absence of a workload and not a measurement"
  [ "$distinct" -le "$dynamic" ] || fail "distinct $distinct exceeds dynamic $dynamic, which is a counter wired to the wrong loop"
  [ "$distinct" -le 65536 ] || fail "distinct $distinct exceeds the 65536 words the counters can hold"
fi

# The workload is the app's own launch path, and it stops where the platform stops it: the line below says where, so a
# reader can tell a short workload from a probe that never ran the app.
stop=$(grep -E '^vm error: ' "$WORK/on.log" | tail -1)
[ -n "$stop" ] && echo "b1 words: the launch path stopped at: $stop"

if [ "$failures" -eq 0 ]; then
  echo "b1 words: a run with --words prints both counts, distinct not larger than dynamic, and a run without it prints none"
  echo "record: b1 words $line on this host"
else
  echo "b1 words: $failures failure(s)" >&2
  exit 1
fi
