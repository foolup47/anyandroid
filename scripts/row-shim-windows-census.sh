#!/usr/bin/env bash
# What the Windows platform provides, measured from the platform's own export tables (docs/DECISIONS.md entry 331).
#
# The question `crates/shim/windows-provided.txt` answers is "does the platform provide this name", not "does this
# binary import it": a guest calls socket whether or not our test binary links ws2_32. So the measurement reads the
# export directory of every DLL in the system directory once, builds a name to library index, and answers for every
# name in the guest census. The index's own numbers - DLLs read, names held, milliseconds - are printed, because a scan
# of several thousand files needs a cost on the record.
#
# The checked-in file is compared against a fresh measurement in both directions: a name the platform provides and the
# file lacks, and a name the file claims and the measurement does not support, both fail. Zero provided names is its own
# refusal, because zero is the state entry 321 found. Regenerating the file is a deliberate act, not a side effect of
# running the gate:
#
#   cargo run -q -p anyandroid-native --example hostresolve -- index \
#     crates/shim/census/luanti.symbols.txt --write crates/shim/windows-provided.txt
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_windows "shim windows census" "reads the export tables of the DLLs in the system directory, and there is no such directory off Windows"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

guest=${SHIM_GUEST:-luanti}
export SHIM_GUEST="$guest"
census=crates/shim/census/$guest.symbols.txt
[ -f "$census" ] || { echo "shim windows census: there is no census at $census for the guest $guest"; exit 1; }

system_dir="${SystemRoot:-C:\\Windows}/System32"
provided=$(mktemp)
trap 'rm -f "$provided"' EXIT

set +e
out=$(cargo run -q -p anyandroid-native --example hostresolve -- index "$census" --system-dir "$system_dir" \
        --routed crates/shim/windows-routed-libraries.txt --print-file 2>&1)
rc=$?
set -e
# The whole log, including the block the file would be written from: the numbers in crates/shim/windows-provided.txt
# have to be traceable to a run, and a run's log is the only place that survives (docs/DECISIONS.md entry 332).
echo "$out"
[ "$rc" = 0 ] || { echo "shim windows census: the index did not complete (exit $rc); its own line above says which part failed"; exit 1; }

# The names come out of the marked block and nowhere else. Parsing the prose is how the summary line became a name.
python3 scripts/routed-block.py <<< "$out" > "$provided" || {
  echo "shim windows census: the routed block could not be read; its own line above says why"; exit 1; }

python3 scripts/windows-pe.py compare --provided "$provided" --baseline crates/shim/windows-provided.txt
