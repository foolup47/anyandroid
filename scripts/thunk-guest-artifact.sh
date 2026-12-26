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

# Both files are the artifact, and the upload step cannot say so: `if-no-files-found` is a property of the step and the step
# is satisfied by any one of its paths matching, so a present `.so` beside a missing sha256 was a success. The assertion is
# here, where the row fails by name, and not in a step of its own, because scripts/row-parity.py reads a job step that is not
# a gate row as a row the gate does not run (docs/DECISIONS.md entry 808).
for f in "$out/thunk-guest.so" "$out/thunk-guest.sha256"; do
  [ -f "$f" ] || {
    echo "thunk guest artifact: FAILED: $f is not there, and the Windows job compares the sha256 with the bytes it was given"
    exit 1
  }
done
echo "thunk guest artifact: the guest and the record of its bytes are both in $out"
