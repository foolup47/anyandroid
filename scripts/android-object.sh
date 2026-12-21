#!/usr/bin/env bash
# Fetch the real x86_64 Android object the loader is measured against (docs/DECISIONS.md entry 89).
#   scripts/android-object.sh [DIR]     leaves the object in DIR (default target/android-object)
#
# Nothing third-party is committed: the APK is fetched at run time from a pinned URL, checked against a
# pinned sha256, and only the one object inside it is kept. If the bytes are not the pinned bytes the
# script fails, because a measurement of some other file is not the measurement the entry reports.
#
# What it is, so a reader can judge it:
#   app         Dolphin Emulator (org.dolphinemu.dolphinemu), versionCode 42460, from F-Droid
#   licence     GPL-2.0-or-later, as F-Droid's own page for the app states
#   provenance  F-Droid's build of the app's own sources; the APK is signed by F-Droid
#   object      lib/x86_64/libmain.so inside it, the app's main native library
#
# The licence is why the object is never committed and why this repository makes no use of it beyond
# counting its imports: GPL-2.0-or-later, and adoption is Ayman's decision, not this script's.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=${1:-target/android-object}
APK_SHA256=5279425e01c552ba6cde1adc7f08f1c1f5b8f9271c2418a4ad849ee4106ee719
SO_SHA256=3c9999b9aedf6af505ff7b3fd28ad2f86b80d6a0c958608b1399e8e56b151c81
APK=org.dolphinemu.dolphinemu_42460.apk
mkdir -p "$DIR"
echo "android-object: Dolphin Emulator (org.dolphinemu.dolphinemu) versionCode 42460, F-Droid, GPL-2.0-or-later"
echo "android-object: pinned apk sha256 $APK_SHA256"

sum() { sha256sum "$1" | cut -d' ' -f1; }

if [ -f "$DIR/$APK" ] && [ "$(sum "$DIR/$APK")" = "$APK_SHA256" ]; then
  echo "android-object: using the copy already at $DIR/$APK"
else
  # F-Droid moves an older version out of /repo into /archive; either location, same pinned bytes. Each location is
  # tried through scripts/fetch.sh, which prints the downloader's own exit status and stderr per attempt and tells a
  # downloader error apart from no bytes and from the wrong bytes (docs/DECISIONS.md entry 335).
  . scripts/fetch.sh
  fetched=""
  wrong=0
  for url in "https://f-droid.org/repo/$APK" "https://f-droid.org/archive/$APK"; do
    rc=0
    fetch_pinned "android-object" "$url" "$DIR/$APK" "$APK_SHA256" || rc=$?
    if [ "$rc" -eq 0 ]; then
      fetched=$url
      break
    fi
    # One location answering with the wrong bytes is a defect even if the other has no bytes at all: the pinned input
    # changed under us somewhere, and a caller that turned that into "no network" would hide it (docs/DECISIONS.md
    # entries 688 and 691).
    [ "$rc" -ne 3 ] && wrong=1
  done
  if [ -z "$fetched" ]; then
    if [ "$wrong" -eq 1 ]; then
      echo "android-object: FAILED: the bytes came back and are not the pinned apk, so the pinned input changed under us; this is a defect, not an environment" >&2
      exit 1
    fi
    echo "android-object: could not fetch the pinned apk from either location, which is an environment; this row measures nothing" >&2
    exit 3
  fi
fi

echo "android-object: apk $(wc -c <"$DIR/$APK") bytes sha256 $(sum "$DIR/$APK")"

python3 - "$DIR/$APK" "$DIR/libmain.so" <<'PY'
import sys, zipfile, os
apk, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    names = [n for n in z.namelist() if n.endswith(".so")]
    print("android-object: %d objects in the apk" % len(names))
    for n in sorted(names):
        print("android-object:   %s %d bytes" % (n, z.getinfo(n).file_size))
    with z.open("lib/x86_64/libmain.so") as src, open(out, "wb") as dst:
        dst.write(src.read())
    # The two dex files the JNI row measures the value against.
    for dex in ("classes.dex", "classes2.dex"):
        with z.open(dex) as src, open(os.path.join(os.path.dirname(out), dex), "wb") as dst:
            dst.write(src.read())
        print("android-object: %s %d bytes" % (dex, z.getinfo(dex).file_size))
PY

got=$(sum "$DIR/libmain.so")
echo "android-object: object $DIR/libmain.so $(wc -c <"$DIR/libmain.so") bytes sha256 $got"
if [ "$got" != "$SO_SHA256" ]; then
  echo "android-object: the object is not the pinned object (wanted $SO_SHA256)" >&2
  exit 1
fi
echo "android-object: pinned object sha256 $SO_SHA256"
