#!/bin/bash
# The map a build writes and the map a reader opens are two names for one file, and nothing in the tree compared them: the
# placement wrote a name, the resolver asked for a name, and a Windows run found the map beside the image while the reader
# looked for a name nothing had written (docs/DECISIONS.md entries 845 and 846).
#
# This row runs both sides on the same image and prints both. The producer is scripts/place-example-map.sh; the reader is
# `map_for` in scripts/fault-functions.py, which is the function that turns a fault record's module path into a map. A row
# that passed because both sides were one literal would prove nothing, so the two sides are computed from the two programs
# and the row fails when they differ.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "map name: FAILED: $1" >&2; failures=$((failures + 1)); }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/examples" "$work/elsewhere"
: > "$work/examples/p0_control.exe"
printf 'p0 control map\n' > "$work/elsewhere/p0_control.map"
image="$work/examples/p0_control.exe"

if ! placed_out=$(bash scripts/place-example-map.sh "$image" - "$work/elsewhere/p0_control.map" 2>&1); then
  fail "the placement wrote nothing for $image, and its own words are: $placed_out"
fi
placed=$(printf '%s\n' "$placed_out" | sed -n 's/^place map: \(.*\) from .*$/\1/p' | tail -1)
read_path=$(python3 - "$image" <<'PY'
import importlib.util
import sys
spec = importlib.util.spec_from_file_location("fault_functions", "scripts/fault-functions.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
print(module.map_for(sys.argv[1], []) or "")
PY
)
# The two sides are compared by identity and digest, not by their text. On Windows the placement echoes the path in MSYS
# form and `map_for` returns the Windows form of the same file, so a string comparison reds on a spelling while the two
# names point at one map - which is what this row did on its first Windows run (docs/DECISIONS.md entry 848). `realpath`
# runs in this shell because that is the shell that understands the form the placement printed.
placed_real=$(realpath "$placed" 2> /dev/null || printf '%s' "$placed")
read_real=$(realpath "$read_path" 2> /dev/null || printf '%s' "$read_path")
compare_rc=0
compare=$(python3 scripts/compare-map-identity.py "$placed_real" "$read_real") || compare_rc=$?
printf '%s\n' "$compare" | sed 's/^/map name: /'
if [ -z "$placed" ]; then
  fail "the placement reported no destination, so there is no producer side to compare"
elif [ "$compare_rc" -ne 0 ]; then
  fail "the placement wrote $placed and the resolver asks for ${read_path:-nothing}, and their resolved bytes differ, so the map is beside the image and unreadable to the row that needs it"
else
  echo "map name: the placement and the resolver resolve to one file with one digest for a .exe image"
fi

# The other direction, on the same pair: an image with no `.exe` must still agree, because the resolver appends `.map` to
# whatever module path it is given and the placement must land on that name for a bare image too.
: > "$work/examples/bare"
printf 'bare map\n' > "$work/elsewhere/bare.map"
if ! bare_out=$(bash scripts/place-example-map.sh "$work/examples/bare" - "$work/elsewhere/bare.map" 2>&1); then
  fail "the placement wrote nothing for a bare image, and its own words are: $bare_out"
fi
bare_placed=$(printf '%s\n' "$bare_out" | sed -n 's/^place map: \(.*\) from .*$/\1/p' | tail -1)
bare_read=$(python3 - "$work/examples/bare" <<'PY'
import importlib.util
import sys
spec = importlib.util.spec_from_file_location("fault_functions", "scripts/fault-functions.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
print(module.map_for(sys.argv[1], []) or "")
PY
)
bare_rc=0
bare_compare=$(python3 scripts/compare-map-identity.py "$(realpath "$bare_placed" 2> /dev/null || printf '%s' "$bare_placed")" "$(realpath "$bare_read" 2> /dev/null || printf '%s' "$bare_read")") || bare_rc=$?
printf '%s\n' "$bare_compare" | sed 's/^/map name: /'
if [ "$bare_rc" -ne 0 ] || [ -z "$bare_placed" ]; then
  fail "a bare image's placement and resolver do not resolve to one file: $bare_placed against ${bare_read:-nothing}"
fi

if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "map name: the placement and the resolver name the same file for a .exe image and for a bare one, and both sides are printed above"
