#!/usr/bin/env bash
# Where in the frame did the app's text land, and is the box the typed character? This is the
# measurement bundle AD's instrument, and it is the same script CI runs on the Windows job:
#   scripts/editor-frame-bands.sh
#   ANYANDROID_BIN     the binary to run (default target/debug/anyandroid)
#   ANYANDROID_BUILD   what the caller knows about how that binary was built, printed as stated
#
# Three windowed rows of the same binary and the same APK: one with --key 65 ("A"), one with --key 66
# ("B"), and the negative control with no key. Two keys in one run cannot be delivered - the CLI carries
# a single --key - so the second character is the discriminator: if the box in the content region moves
# or changes shape between the two keyed rows, the box is the character and not the caret or a fixed
# decoration.
#
# It prints, for every row: the non-white count split by band, the content band's bounding box, the
# frame's bytes and sha256, and a colour census of the bar band. Then the pixel differences between the
# rows, split by band. Then one line per measurement saying what it can and cannot show, because a
# number whose reach is not stated is how the previous attribution went wrong (docs/DECISIONS.md
# entry 63 correcting entry 61).
#
# The window path is Windows only: elsewhere the run refuses with "windows are only implemented on
# Windows", so this script measures nothing on Linux and says so rather than printing empty rows.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${ANYANDROID_BIN:-target/debug/anyandroid}
[ -x "$BIN" ] || {
  echo "editor-frame-bands: no binary at $BIN (cargo build -p anyandroid-cli --features render)" >&2
  exit 1
}
APK=$(bash scripts/editor-apk.sh)
WORK=target/editor
mkdir -p "$WORK"
BAR_HEIGHT=56
python3 - "$APK" "$WORK/classes.dex" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    open(sys.argv[2], "wb").write(z.read("classes.dex"))
PY
CLASS='Lorg/billthefarmer/editor/Editor;'
echo "==================== editor frame bands ===================="
echo "binary: $BIN"
echo "apk: $APK (sha256 verified)"
echo "build (stated by the caller): ${ANYANDROID_BUILD:-not stated}"
echo "bands: bar rows 0..$((BAR_HEIGHT - 1)) (y < $BAR_HEIGHT), content rows $BAR_HEIGHT.. (y >= $BAR_HEIGHT)"
echo "keys: 65 (A) and 66 (B), one per row; two keys in one run cannot be delivered, the CLI carries one --key"
# The instruments are measured before their numbers are believed: each builds frames with a known
# answer and checks its own measurement first, and both print what they checked.
python3 scripts/dev/frame-bands.py --self-test | sed 's/^/instrument: /'
python3 scripts/dev/frame-diff.py --self-test | sed 's/^/instrument: /'
fail=0
run_row() {
  local name=$1 key=$2 status=0
  local args=(--window --auto-close-ms 4000 --frame-out "$WORK/bands-$name.png" --fonts assets/fonts)
  [ -n "$key" ] && args+=(--key "$key")
  "$BIN" run-activity "${args[@]}" --apk "$APK" --package org.billthefarmer.editor \
    "$WORK/classes.dex" "$CLASS" >"$WORK/bands-$name.log" 2>&1 || status=$?
  # The report goes to stderr and only the exit status to stdout, so the caller can capture the status
  # without swallowing the report: the first version of this script captured the whole row into a
  # variable, so the real frames printed no bands and no census at all (docs/DECISIONS.md entry 65).
  {
  echo "---- row: $name${key:+ (--key $key)}"
  echo "exit status: $status"
  echo "count line: $(grep -E '^count: ' "$WORK/bands-$name.log" | tail -1 || true)"
  echo "last count text: $(grep -oE 'count_text=.*' "$WORK/bands-$name.log" | tail -1 || true)"
  echo "last error: $(grep -E 'vm error|^error:' "$WORK/bands-$name.log" | tail -1 || true)"
  if [ -s "$WORK/bands-$name.png" ]; then
    echo "frame: $WORK/bands-$name.png, bytes $(wc -c <"$WORK/bands-$name.png" | tr -d ' '), sha256 $(sha256sum "$WORK/bands-$name.png" | cut -d' ' -f1)"
    python3 scripts/dev/frame-bands.py "$WORK/bands-$name.png" --bar-height "$BAR_HEIGHT" | sed 's/^/  /'
    # The census for both bands, before any difference is computed: the count of non-white pixels says
    # where they are, not what colour they are, and a band with no white pixels can never register a
    # glyph of any colour (docs/DECISIONS.md entry 63).
    python3 scripts/dev/frame-diff.py colors "$WORK/bands-$name.png" --band bar --bar-height "$BAR_HEIGHT" --top 6 | sed 's/^/  /'
    python3 scripts/dev/frame-diff.py colors "$WORK/bands-$name.png" --band content --bar-height "$BAR_HEIGHT" --top 6 | sed 's/^/  /'
  else
    echo "frame: NO FRAME WAS WRITTEN ($WORK/bands-$name.png is missing or empty)"
    fail=1
  fi
  [ "$status" = 0 ] || { echo "row $name exited $status"; fail=1; }
  } >&2
  echo "$status"
}
status_a=$(run_row keyA 65)
status_b=$(run_row keyB 66)
status_c=$(run_row nokey "")
echo "---- differences between rows"
for pair in "keyA nokey" "keyB nokey" "keyA keyB"; do
  set -- $pair
  if [ -s "$WORK/bands-$1.png" ] && [ -s "$WORK/bands-$2.png" ]; then
    python3 scripts/dev/frame-diff.py diff "$WORK/bands-$1.png" "$WORK/bands-$2.png" --bar-height "$BAR_HEIGHT" | sed 's/^/  /'
  else
    echo "  $1 vs $2: not compared, a frame is missing"
    fail=1
  fi
done
echo "---- what each measurement can and cannot show"
echo "1. the non-white count per band says where non-white pixels are, not what colour they are: a band"
echo "   with no white pixels in it cannot register a glyph of any colour, because the count only moves"
echo "   when a pixel leaves or joins white."
echo "2. the pixel difference between two rows in the same band says whether those two frames differ"
echo "   there at all; a zero in the bar band means the two rows drew the same pixels in the bar, and a"
echo "   non-zero count without a box says nothing about what changed."
echo "3. the colour census says which colours are present and how many pixels each covers, so a flat"
echo "   band and a band with a mark are distinguishable; it does not say which colour is text."
echo "4. the content bounding box says where the differing pixels are and how big the box is; whether"
echo "   the box is the typed character is argued from the two keyed rows differing from each other,"
echo "   not from the box alone."
echo "result: $([ $fail = 0 ] && echo PASS || echo FAIL)"
echo "==========================================================="
exit $fail
