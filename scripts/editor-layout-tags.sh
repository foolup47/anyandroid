#!/usr/bin/env bash
# The tag list of the target app's own layouts: every XML tag the inflater has to have a class for.
#   scripts/editor-layout-tags.sh --write    write crates/ui/tests/fixtures/editor-layout-tags.txt
#   scripts/editor-layout-tags.sh --check    fail if the checked-in list no longer matches the APK
#
# Extracted from the pinned APK with aapt2, the resource oracle this project already trusts, so the
# list is the app's real tags and not the ones somebody remembered. The file carries the APK's sha256
# and this script's name, and crates/ui/tests/editor_tags.rs fails by name if a tag in the list has no
# class. Framework class names only: no byte of the app is stored here (see docs/DECISIONS.md).
set -euo pipefail
cd "$(dirname "$0")/.."
MODE=${1:---check}
case "$MODE" in
  --write | --check) ;;
  *) echo "usage: $0 [--write|--check]" >&2; exit 2 ;;
esac
T=target/tools
AV=8.13.2-14304508
if [ ! -x "$T/aapt2" ]; then
  mkdir -p "$T"
  curl -fsSL -o "$T/aapt2.jar" "https://dl.google.com/android/maven2/com/android/tools/build/aapt2/$AV/aapt2-$AV-linux.jar"
  unzip -o -q "$T/aapt2.jar" aapt2 -d "$T"
  chmod +x "$T/aapt2"
fi
APK=$(bash scripts/editor-apk.sh)
SHA=$(sha256sum "$APK" | cut -d' ' -f1)
AAPT2=$("$T/aapt2" version 2>&1 | head -1)
# The layout files the app ships, read from the resource table itself rather than assumed.
FILES=$("$T/aapt2" dump resources "$APK" |
  awk '/^  type layout/{f=1;next} /^  type /{f=0} f' |
  sed -nE 's/.*\(file\) (res\/[^ ]+) type=XML/\1/p' | sort -u)
[ -n "$FILES" ] || { echo "editor-layout-tags: the APK has no layout resources" >&2; exit 1; }
TAGS=$(
  for f in $FILES; do "$T/aapt2" dump xmltree --file "$f" "$APK"; done |
    sed -nE 's/^ *E: ([A-Za-z0-9_.]+).*/\1/p' | sort -u
)
[ -n "$TAGS" ] || { echo "editor-layout-tags: no element tags came out of the layouts" >&2; exit 1; }
OUT=crates/ui/tests/fixtures/editor-layout-tags.txt
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
{
  echo "# The XML tags the target app's layouts use, one per line, sorted."
  echo "# crates/ui/tests/editor_tags.rs fails by name if one of them has no class in the inflater"
  echo "# (crates/ui/src/view_kinds.rs), because a tag with no class is a screen that cannot open."
  echo "#"
  echo "# Source: org.billthefarmer.editor 1.98, sha256 $SHA"
  echo "# Extracted by scripts/editor-layout-tags.sh with aapt2 $AAPT2 from these layout files:"
  echo "#   $(echo $FILES)"
  echo "# Framework class names only: no byte of the app is stored in this repository."
  echo "# Regenerate: bash scripts/editor-layout-tags.sh --write"
  echo "$TAGS"
} >"$tmp"
count=$(echo "$TAGS" | wc -l)
if [ "$MODE" = "--write" ]; then
  cp "$tmp" "$OUT"
  echo "wrote $OUT ($count tags)"
elif diff -u "$OUT" "$tmp"; then
  echo "$OUT matches the pinned APK ($count tags)"
else
  echo "editor-layout-tags: $OUT is stale; run scripts/editor-layout-tags.sh --write and read the diff" >&2
  exit 1
fi
