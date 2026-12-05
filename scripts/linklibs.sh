#!/usr/bin/env bash
# Linux only: make libfreetype.so / libfontconfig.so linkable when only the runtime packages are installed.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target/linklibs
for lib in freetype fontconfig; do
  f=$(ls /usr/lib/x86_64-linux-gnu/lib$lib.so* /usr/lib/lib$lib.so* 2>/dev/null | head -1 || true)
  [ -n "$f" ] || { echo "lib$lib not installed"; exit 1; }
  ln -sf "$f" target/linklibs/lib$lib.so
done
echo "linklibs ok"
