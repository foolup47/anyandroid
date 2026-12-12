#!/usr/bin/env bash
# What the Windows platform provides, measured from the image and the system's own export tables (docs/DECISIONS.md
# entry 323).
#
# The Linux census reads six .so files with nm. Neither half of that exists on Windows, so the shim's host set is empty
# there and every name a guest could call is classified as trapped - the state entry 321 found. This row measures the
# other way: it reads the import table of the image the shim's code links into, resolves each imported library out of
# the system directory, reads that library's export directory, and counts how many of the guest's census names the
# platform provides. The count is compared against `crates/shim/windows-provided.txt`, which build.rs consults, and the
# comparison fails in both directions and on zero.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_windows "shim windows census" "reads the import table of a PE image and the export tables in the system directory, and neither exists off Windows"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

guest=${SHIM_GUEST:-luanti}
export SHIM_GUEST="$guest"
census=crates/shim/census/$guest.symbols.txt
[ -f "$census" ] || { echo "shim windows census: there is no census at $census for the guest $guest"; exit 1; }

# The shim is a static library (crates/shim/Cargo.toml, crate-type staticlib and rlib), so there is no shim image whose
# imports could be read: the imports are those of the binary that links it. The shim's own test binary is that binary
# today, and the step says so rather than leaving a reader to guess which PE was measured.
# The image is the one cargo says it wrote, not one this row guessed at. The pattern this replaced -
# target/debug/deps/anyandroid_shim-*.exe - was wrong on every host, not only on Windows: cargo writes the shim's test
# harness under target/debug/build/anyandroid-shim/<hash>/out/ (docs/DECISIONS.md entry 329).
image=$(python3 scripts/cargo-artifact.py --executable -- cargo test -p anyandroid-shim --no-run) || {
  echo "shim windows census: cargo did not report a test binary for anyandroid-shim; its own report is above"; exit 1; }
[ -f "$image" ] || { echo "shim windows census: cargo named $image and it is not there"; exit 1; }
echo "shim windows census: the image read is $image, the shim's own test binary"

# What the image asks for, read out of the image by this tree's own reader: no side effects, no system directory, just
# the import table (docs/DECISIONS.md entry 330).
set +e
imports=$(python3 scripts/windows-pe.py imports "$image" --json 2>&1)
rc=$?
set -e
[ "$rc" = 0 ] || { echo "$imports"; echo "shim windows census: the reader could not read $image (exit $rc); its line above says why"; exit 1; }
libraries=$(python3 -c 'import json,sys; print(" ".join(entry["library"] for entry in json.loads(sys.argv[1])))' "$imports") || {
  echo "shim windows census: the reader's output was not the JSON this row expects: $imports"; exit 1; }
[ -n "$libraries" ] || { echo "shim windows census: the reader found no import libraries in $image"; exit 1; }
echo "shim windows census: the image imports from: $libraries"

# The other half is the platform's answer, not our inference: LoadLibrary and GetProcAddress in a helper that does
# nothing else. An import like api-ms-win-crt-stdio-l1-1-0.dll is not a file, and asking the filesystem about it is
# asking a question the filesystem does not answer (docs/DECISIONS.md entry 330).
set +e
out=$(cargo run -q -p anyandroid-native --example hostresolve -- "$census" $libraries 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "shim windows census: the loader helper did not complete (exit $rc); the lines above say whether a library failed to load"; exit 1; }

provided=$(mktemp)
trap 'rm -f "$provided"' EXIT
sed -n 's/^host-resolve: \(.*\) provided$/\1/p' <<< "$out" > "$provided"

python3 scripts/windows-pe.py compare --provided "$provided" --baseline crates/shim/windows-provided.txt
echo "shim windows census: the platform's own libraries provide the names on the baseline, measured from the image and System32"
