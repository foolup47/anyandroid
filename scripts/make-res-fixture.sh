#!/usr/bin/env bash
# Rebuild crates/apk/tests/resfix.* from crates/apk/tests/resfix/ with Google's aapt2 + android.jar.
# aapt2 is the ORACLE for the resources.arsc / binary-XML tests: its `dump` output is stored as *.expected.
# Tools are downloaded to target/tools (not shipped, not part of AnyAndroid; they carry the Android SDK terms).
set -euo pipefail
cd "$(dirname "$0")/.."
T=target/tools; mkdir -p $T
AV=8.13.2-14304508
# The two vendor artefacts go through scripts/fetch.sh, which carries the budget, the backoff and the second-URL rule: a bare
# curl here is a step that a CDN's 429 can red, and on 2026-12-24 a bare curl in another script skipped a whole Windows gate
# (docs/DECISIONS.md entry 763). Each is pinned to its digest, and the version beside it is checked against the pin, because a
# pin that outlives the version it belongs to is a check that fails for the wrong reason.
. "$(dirname "$0")/fetch.sh"
aapt2_sha=839609d6d776d6dd60a02aa577d97193ce3e650cf1deaabf062321e23bbd6bf6
platform_sha=5323311cc3e4ad614f0b8053c72b651726f3422448cedd39e48f00737cda8ad0
[ "$AV" = 8.13.2-14304508 ] || { echo "make-res-fixture: FAILED: AV is $AV and the pinned digests belong to 8.13.2-14304508, so one of the two moved" >&2; exit 1; }
[ -x $T/aapt2 ] || { fetch_pinned "aapt2" "https://dl.google.com/android/maven2/com/android/tools/build/aapt2/$AV/aapt2-$AV-linux.jar" "$T/aapt2.jar" "$aapt2_sha" || exit 1; unzip -o -q $T/aapt2.jar aapt2 -d $T; chmod +x $T/aapt2; }
[ -f $T/android-34.jar ] || { fetch_pinned "platform-34" "https://dl.google.com/android/repository/platform-34-ext7_r02.zip" "$T/plat.zip" "$platform_sha" || exit 1; unzip -o -q -j $T/plat.zip 'android-34/android.jar' -d $T; mv $T/android.jar $T/android-34.jar; }
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT

# build <fixture dir under crates/apk/tests> <output stem>: hex is the checked-in artifact, never a binary.
build() {
  local F=crates/apk/tests/$1 stem=crates/apk/tests/$2
  rm -rf "$W/res.zip" "$W/app.apk"
  $T/aapt2 compile --dir $F/res -o $W/res.zip
  $T/aapt2 link -I $T/android-34.jar --manifest $F/AndroidManifest.xml --min-sdk-version 24 --target-sdk-version 34 -o $W/app.apk $W/res.zip
  (xxd -p $W/app.apk | tr -d "\n"; echo) > $stem.apk.hex
  $T/aapt2 dump resources $W/app.apk > $stem.resources.expected
  # CI has no aapt2: it compares against these recorded files, so they carry the exact aapt2 and
  # android.jar that produced them. A different aapt2 is a deliberate regeneration, not a re-bless.
  { $T/aapt2 version 2>&1; echo "android-34.jar sha256 $(sha256sum $T/android-34.jar | cut -d' ' -f1)"; } > $stem.aapt2-version
  echo "ok: $1 -> $2.apk.hex ($(wc -c < $W/app.apk) bytes)"
}

build resfix resfix
$T/aapt2 dump xmltree --file res/layout/main.xml $W/app.apk > crates/apk/tests/resfix.layout.expected
# The resource path (Resources.getString / getStringArray) needs a string and a string array of its own.
build respath respath
# Styles: a parent chain, a framework parent, enum and flag items, a styled string and a multi-line
# string. The theme work reads exactly these, and a style without a parent hides half of them.
build resstyle resstyle
# Priority order: five styles that disagree on one attribute, one per step of the theme order.
build resprio resprio
# Per-side padding and layout_gravity, horizontal and vertical: the editor's count TextView uses
# paddingLeft, paddingRight and layout_gravity right.
build respad respad
$T/aapt2 dump xmltree --file res/layout/pad.xml $W/app.apk > crates/apk/tests/respad.layout.expected
$T/aapt2 dump xmltree --file res/layout/bar_right.xml $W/app.apk > crates/apk/tests/respad.bar_right.expected
$T/aapt2 dump xmltree --file res/layout/bar_vcenter.xml $W/app.apk > crates/apk/tests/respad.bar_vcenter.expected
$T/aapt2 dump xmltree --file res/layout/bar_right_two_lines.xml $W/app.apk > crates/apk/tests/respad.bar_right_two_lines.expected
