#!/bin/bash
# Build the guest the throw row measures, and record the sha256 of the exact bytes, for the Windows job to download.
#
# Why it exists: the guest carries its own unwinder and is built by a C++ compiler for an ELF target, which the Windows
# runner does not have. The fixture job builds it here and hands it over with the sha256 of the bytes it built, and the
# Windows row compares the sha256 of the file it was given with that number, so the two runs are shown to measure the same
# guest rather than a guest of the same name (docs/DECISIONS.md entry 461).
#
# It is a script rather than a multi-line `run:` block because scripts/row-parity.py reads a multi-line block's first line
# as a row name and reports the job as running a row the gate does not.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-target/handed-over}
mkdir -p "$out"
g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/thunk-guest.so" fixtures/thunk/unwind-guest.cpp
sha256sum "$out/thunk-guest.so" | cut -d' ' -f1 > "$out/thunk-guest.sha256"
echo "thunk guest artifact: $out/thunk-guest.so, $(stat -c %s "$out/thunk-guest.so") bytes, sha256 $(cat "$out/thunk-guest.sha256")"
