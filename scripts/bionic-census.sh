#!/usr/bin/env bash
# The bionic census row (docs/DECISIONS.md entries 124, 127 and 128): attribute every import the measured app's
# x86_64 libraries carry, to the object's own version need where it has one, to the platform library whose version
# script exports it where it does not, or to nothing.
#   scripts/bionic-census.sh
#
# Two commands and one row, because the census cannot answer the unversioned names without the maps, and a row
# that fetched them on the side would hide which bytes it read. scripts/bionic-maps.py resolves the tag to a
# commit per repository, pins every file by sha256 and fails on any other bytes; the APK is fetched by
# scripts/android-object.sh, which runs before this row. Nothing third-party is committed.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/android-object.sh > /dev/null || { echo "bionic-census: could not fetch the pinned apk" >&2; exit 1; }
python3 scripts/bionic-maps.py --dir target/bionic-maps
python3 scripts/bionic-census.py --apk target/android-object/org.dolphinemu.dolphinemu_42460.apk --maps target/bionic-maps
