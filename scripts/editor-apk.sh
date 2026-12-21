#!/usr/bin/env bash
# Put the pinned target APK at a path, verified, without ever committing it.
#   scripts/editor-apk.sh [OUT]     prints the path; fetches it from F-Droid when it is not there.
#
# The target is org.billthefarmer.editor 1.98. It is a GPL-3.0 app's data, so it is fetched and thrown
# away rather than stored in this repository; docs/DECISIONS.md records why a committed copy was
# declined. A hash mismatch is an error, never a warning: a different APK is a different target.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${1:-target/editor-198.apk}
URL=https://f-droid.org/repo/org.billthefarmer.editor_198.apk
SHA=343d17e11d0914e1a7708df2781580a0413e52501c0a41d91f7ef725d9615fe9
if [ ! -f "$OUT" ]; then
  mkdir -p "$(dirname "$OUT")"
  # scripts/fetch.sh prints the downloader's own exit status and stderr per attempt, and tells a downloader error apart
  # from no bytes and from the wrong bytes (docs/DECISIONS.md entry 335).
  . scripts/fetch.sh
  rc=0
  fetch_pinned "editor-apk" "$URL" "$OUT" "$SHA" || rc=$?
  if [ "$rc" -eq 3 ]; then
    echo "editor-apk: could not fetch the pinned APK from F-Droid, which is an environment; the attempts' own words are above" >&2
    exit 3
  elif [ "$rc" -ne 0 ]; then
    echo "editor-apk: FAILED: the bytes came back and are not the pinned APK (exit $rc), so the pinned input changed under us; the attempts' own words are above" >&2
    exit 1
  fi
fi
if ! echo "$SHA  $OUT" | sha256sum -c - >/dev/null; then
  echo "editor-apk: $OUT is not the pinned APK (sha256 mismatch, expected $SHA)" >&2
  exit 1
fi
echo "$OUT"
