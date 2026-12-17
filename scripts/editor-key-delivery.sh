#!/usr/bin/env bash
# Does the app answer a key with its own text? This is the M5 text-change witness, and it is the same
# script CI runs:
#   scripts/editor-key-delivery.sh            the two headless rows (both jobs)
#   scripts/editor-key-delivery.sh --window   also the two windowed rows, which measure a frame
#                                             (Windows only: the window path is implemented there and
#                                             refuses elsewhere with "windows are only implemented on
#                                             Windows")
#   ANYANDROID_BIN     the binary to run (default target/debug/anyandroid)
#   ANYANDROID_BUILD   what the caller knows about how that binary was built, printed as stated
#
# Two rows, same binary and same APK: one with --key 65, one without. The second is the negative
# control, and it is what makes the first mean anything.
#
# With --window it also splits each frame's non-white count into the bar band and the content band
# (scripts/dev/frame-bands.py), because one number for the whole frame cannot say whether the app drew
# in its bar or in its editor, and that difference is the whole of the milestone sentence
# (docs/DECISIONS.md entry 61).
#
# The script asserts nothing about the text it expects. It prints what the app produced, and the pass
# condition is that the app's own count text is non-empty in the key row and empty in the control row
# (docs/DECISIONS.md entry 60). With --window it also prints both frame hashes and both non-white
# counts whether or not they differ, because equality is the thing most worth seeing, and it fails if
# the two frames are identical: at that point the app drew text and the capture did not see it.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
BIN=${ANYANDROID_BIN:-target/debug/anyandroid}
# A row that measures a binary builds that binary. Without this the row measured whatever was in target/, and a parallel
# chunk's feature-less build of anyandroid-cli left behind a binary with no view tree, so the row failed on a binary it never
# built (docs/DECISIONS.md entry 509). A build the caller states is a caller's claim: it is printed as stated and not re-made.
if [ -z "${ANYANDROID_BUILD:-}" ]; then
  build_out=$(cargo build -p anyandroid-cli --features render 2>&1) || {
    echo "editor-key-delivery: cargo build -p anyandroid-cli --features render failed: $(tail -1 <<<"$build_out")" >&2
    exit 1
  }
  ANYANDROID_BUILD="built by this row: cargo build -p anyandroid-cli --features render"
fi
[ -x "$BIN" ] || {
  echo "editor-key-delivery: no binary at $BIN (cargo build -p anyandroid-cli --features render)" >&2
  exit 1
}
WINDOW=0; [ "${1:-}" = "--window" ] && WINDOW=1
# Where the bar ends and the content begins, in frame rows. The window's own action bar is 56px high,
# and 360 x 56 = 20160 is exactly the non-white count every launch frame has printed (docs/DECISIONS.md
# entries 50 and 61), so the boundary is stated here and named in every line that uses it.
BAR_HEIGHT=56
APK=$(bash scripts/editor-apk.sh)
WORK=target/editor
mkdir -p "$WORK"
python3 - "$APK" "$WORK/classes.dex" <<'PY'
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as z:
    open(sys.argv[2], "wb").write(z.read("classes.dex"))
PY
CLASS='Lorg/billthefarmer/editor/Editor;'
# A count line the app's own Runnable produced: the pump prints it when a delivered message changes the
# count view's text. A non-empty one is Some("..."), so the character after the quote is not a quote.
nonempty='count_text=Some\("[^"]'
fail=0
# The report goes to stderr and only the exit status to stdout, so the caller can capture the status.
run_row() {
  local name=$1 log=$2; shift 2
  local status=0
  "$BIN" run-activity "$@" --apk "$APK" --package org.billthefarmer.editor \
    "$WORK/classes.dex" "$CLASS" >"$log" 2>&1 || status=$?
  {
    echo "---- row: $name"
    echo "command: run-activity $* --apk <pinned apk> --package org.billthefarmer.editor <classes.dex> $CLASS"
    echo "exit status: $status (0 means create, start and resume returned and nothing was left to run)"
    echo "key line: $(grep -E '^key: ' "$log" | tail -1 || true)"
    echo "count line: $(grep -E '^count: ' "$log" | tail -1 || true)"
    echo "last count text: $(grep -oE 'count_text=.*' "$log" | tail -1 || true)"
    echo "last error: $(grep -E 'vm error|^error:' "$log" | tail -1 || true)"
    # Every focus line, not just the count of them: entry 72 claimed a keyed run prints
    # "focus: handle N focused=true" and run #72's log carried no such line anywhere, because this
    # block printed the key and count lines only (docs/DECISIONS.md entries 75 and 77). A line an
    # entry quotes is echoed by the script that writes the log.
    echo "focus lines: $(grep -cE '^focus: ' "$log" || true)"
    grep -E '^focus: ' "$log" || true
    echo "log: $log"
  } >&2
  echo "$status"
}
echo "==================== editor key delivery ===================="
echo "binary: $BIN"
echo "apk: $APK (sha256 verified)"
echo "build (stated by the caller): ${ANYANDROID_BUILD:-not stated}"
status_key=$(run_row "key, --key 65" "$WORK/key.log" --key 65)
status_ctl=$(run_row "negative control, no --key" "$WORK/nokey.log")
# The key row must have produced a non-empty count text, and the control row must not have produced one
# anywhere in its run.
if grep -qE "$nonempty" "$WORK/key.log"; then
  echo "key row: the app set a non-empty count text (pass condition met)"
else
  echo "key row: the app set no non-empty count text (pass condition NOT met)"
  fail=1
fi
# The focus line is part of the pass condition, so it cannot be claimed and be missing again.
if grep -qE '^focus: handle [0-9]+ focused=true$' "$WORK/key.log"; then
  echo "key row: the run focused the editor and the line is in this log (pass condition met)"
else
  echo "key row: no 'focus: handle N focused=true' line in the key log: the focus path did not run, or it did not print"
  fail=1
fi
if grep -qE '^focus: ' "$WORK/nokey.log"; then
  echo "control row: a focus line appeared without a key (nothing should have been focused)"
  fail=1
else
  echo "control row: no focus line, which is right: nothing was typed"
fi
if grep -qE "$nonempty" "$WORK/nokey.log"; then
  echo "control row: the app set a non-empty count text without a key (the control is broken)"
  fail=1
else
  echo "control row: no non-empty count text anywhere in the run (as required)"
fi
[ "$status_key" = 0 ] || { echo "key row exited $status_key"; fail=1; }
[ "$status_ctl" = 0 ] || { echo "control row exited $status_ctl"; fail=1; }
if [ "$WINDOW" = 1 ]; then
  # The frame rows. Same two runs, with a window and --frame-out, so the text has to reach the pixels.
  #
  # Each frame also travels in this log as base64, with the row it belongs to named above the block and
  # its sha256 beside it, because a frame that only exists as a path dies with the runner: nobody can
  # look at the glyph afterwards, and every pixel claim becomes a claim about printed numbers rather
  # than about an image. Decode one with:
  #   sed -n '/editor-key-frame-key: base64 begin/,/editor-key-frame-key: base64 end/p' log \
  #     | grep -v 'editor-key-frame-key:' | tr -d '\n' | base64 -d > frame-key.png
  # and check the file against the sha256 printed under the block. The round trip is checked here, by
  # decoding what was printed and hashing it: a block that silently corrupts would be worse than no
  # block, because it would be looked at and believed.
  for row in key nokey; do
    args=(--window --auto-close-ms 4000 --frame-out "$WORK/frame-$row.png" --fonts assets/fonts)
    [ "$row" = key ] && args+=(--key 65)
    status=0
    "$BIN" run-activity "${args[@]}" --apk "$APK" --package org.billthefarmer.editor \
      "$WORK/classes.dex" "$CLASS" >"$WORK/window-$row.log" 2>&1 || status=$?
    echo "---- window row: $row"
    echo "exit status: $status"
    echo "count line: $(grep -E '^count: ' "$WORK/window-$row.log" | tail -1 || true)"
    echo "last count text: $(grep -oE 'count_text=.*' "$WORK/window-$row.log" | tail -1 || true)"
    echo "drawn: $(grep -iE 'non-white|pixels|presented|drawn' "$WORK/window-$row.log" | tail -2 | tr '\n' ' ' || true)"
    echo "last error: $(grep -E 'vm error|^error:' "$WORK/window-$row.log" | tail -1 || true)"
    if [ -s "$WORK/frame-$row.png" ]; then
      echo "frame-$row: path $WORK/frame-$row.png, bytes $(wc -c <"$WORK/frame-$row.png" | tr -d ' '), sha256 $(sha256sum "$WORK/frame-$row.png" | cut -d' ' -f1)"
    else
      echo "frame-$row: NO FRAME WAS WRITTEN ($WORK/frame-$row.png is missing or empty)"
      fail=1
    fi
    if [ -s "$WORK/frame-$row.png" ]; then
      # The frame itself, labelled with the row it came from so the two blocks cannot be swapped.
      row_note="$([ "$row" = key ] && echo '--key 65' || echo 'no key, the negative control')"
      frame_sha=$(sha256sum "$WORK/frame-$row.png" | cut -d' ' -f1)
      echo "frame-$row: this block is the $row row ($row_note), sha256 $frame_sha"
      b64=$(base64 "$WORK/frame-$row.png" | tr -d '\n')
      echo "editor-key-frame-$row: base64 begin"
      printf '%s\n' "$b64"
      echo "editor-key-frame-$row: base64 end"
      decoded=$(printf '%s' "$b64" | python3 -c "import base64,sys,hashlib; print(hashlib.sha256(base64.b64decode(sys.stdin.read())).hexdigest())" 2>/dev/null || true)
      if [ "$decoded" = "$frame_sha" ]; then
        echo "editor-key-frame-$row: round trip ok, the block above decodes to sha256 $decoded, which is the file's own hash"
      else
        echo "editor-key-frame-$row: ROUND TRIP FAILED, the block above decodes to '${decoded:-nothing}' but the file is $frame_sha; do not trust the block, and do not read a frame out of it"
        fail=1
      fi
      # Where the pixels are. One number for the whole frame cannot tell an app that drew in its bar
      # from one that drew in its editor, and the difference is the whole of the milestone sentence.
      if bands=$(python3 scripts/dev/frame-bands.py "$WORK/frame-$row.png" --bar-height "$BAR_HEIGHT" 2>&1); then
        printf '%s\n' "$bands" | sed 's/^/  /'
      else
        echo "  the band split FAILED on frame-$row.png, so this row says nothing about where its pixels are"
        printf '%s\n' "$bands" | sed 's/^/  /'
        fail=1
      fi
      printed=$(grep -oE '[0-9]+ of [0-9]+ pixels not white' "$WORK/window-$row.log" | tail -1 || true)
      if [ -n "$printed" ]; then
        echo "  the run printed: $printed (its first frames; the file on disk is the last one)"
      fi
    fi
    [ "$status" = 0 ] || { echo "window row $row exited $status"; fail=1; }
    if [ "$row" = key ] && ! grep -qE "$nonempty" "$WORK/window-$row.log"; then
      echo "window key row: the app set no non-empty count text (pass condition NOT met)"
      fail=1
    fi
    if [ "$row" = nokey ] && grep -qE "$nonempty" "$WORK/window-$row.log"; then
      echo "window control row: the app set a non-empty count text without a key"
      fail=1
    fi
  done
  if [ -s "$WORK/frame-key.png" ] && [ -s "$WORK/frame-nokey.png" ]; then
    if cmp -s "$WORK/frame-key.png" "$WORK/frame-nokey.png"; then
      echo "canary: the two frames are IDENTICAL, so the app's text did not reach the pixels (or the capture did not see it)"
      fail=1
    else
      echo "canary: the two frames differ, as they must once the app draws its own text"
    fi
    # The three numbers per row, side by side, and where the keyed row's extra pixels landed.
    content_of() {
      python3 scripts/dev/frame-bands.py "$1" --bar-height "$BAR_HEIGHT" |
        awk '/^frame-bands: content rows/{for(i=1;i<=NF;i++) if($i=="non-white") print $(i-1)}'
    }
    for row in key nokey; do
      echo "bands, $row row: $(python3 scripts/dev/frame-bands.py "$WORK/frame-$row.png" --bar-height "$BAR_HEIGHT" |
        awk '/^frame-bands: total /{sub(/^frame-bands: total /,""); print}')"
    done
    key_content=$(content_of "$WORK/frame-key.png")
    ctl_content=$(content_of "$WORK/frame-nokey.png")
    if [ "${key_content:-x}" = 0 ]; then
      echo "content band: the keyed row drew NOTHING below row $BAR_HEIGHT; the typed character did not reach the content region"
    else
      echo "content band: the keyed row drew ${key_content:-?} non-white pixels below row $BAR_HEIGHT (control: ${ctl_content:-?}), which is the app drawing in its own editor if it is the character"
    fi
  fi
else
  echo "---- window rows: NOT RUN (no --window given; the window path is Windows only, so this job measures no frame)"
fi
echo "result: $([ $fail = 0 ] && echo PASS || echo FAIL)"
echo "==========================================================="
exit $fail
