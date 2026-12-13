#!/usr/bin/env bash
# A1's applier half: a released object is relocated by our loader and every slot it wrote is checked (entry 337).
#
# The object is the pinned Dolphin libmain.so, which is what a released APK carries rather than a fixture we wrote.
# `crates/loader/examples/relocate.rs` loads it through the real `map::load` with a deterministic address per import,
# then reads every slot back out of the image and compares it with a value computed from the file alone. The counts it
# must check are the census's own numbers for this object (entry 316): RELATIVE 45027, R_X86_64_64 3728, and 1174 for
# the GLOB_DAT and JUMP_SLOT slots together (230 + 944).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "a1 relocate" "relocates the pinned released object in this process and reads its slots back"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/android-object.sh > /dev/null || { echo "a1 relocate: could not fetch the pinned object"; exit 1; }
so=target/android-object/libmain.so
[ -f "$so" ] || { echo "a1 relocate: no object at $so after fetching it"; exit 1; }

set +e
out=$(cargo run -q -p anyandroid-loader --example relocate -- "$so" 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "a1 relocate: the loader relocated the object and a slot disagreed, or it could not load it"; exit 1; }

for line in \
  "relocate: RELATIVE 45027 slot(s) checked" \
  "relocate: R_X86_64_64 3728 slot(s) checked" \
  "relocate: GLOB_DAT/JUMP_SLOT 1174 slot(s) checked" \
  "relocate: 49929 slot(s) checked across 3 kind(s), 0 mismatched"
do
  grep -qxF "$line" <<< "$out" || { echo "a1 relocate: the probe did not say: $line"; exit 1; }
done

echo "a1 relocate: the released object is relocated by our loader and every slot it wrote agrees with this file"
