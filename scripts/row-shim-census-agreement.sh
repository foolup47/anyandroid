#!/usr/bin/env bash
# The build's census line and the row's independent classification are the same four numbers, printed in one log.
#
# `crates/shim/build.rs` counts the census as it generates the shim - what it will implement, what the guest provides,
# what it leaves to the host, what it traps. `scripts/a5-data-symbols.py` counts the same 818 names from the host's own
# dynamic symbol tables, by a different route. Until now the agreement between them was an entry's claim, because the
# build's line goes into a report file no gate log carries (docs/DECISIONS.md entry 350). This row prints both and
# fails when they differ, so the entry stops being the place the agreement lives.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim census agreement" "the build's report is produced by build-shim.sh and the row's classification reads the host's ELF tables"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /tmp/shim-census-agreement-build.log 2>&1 ||
  { echo "shim census agreement: the shim did not build"; tail -5 /tmp/shim-census-agreement-build.log; exit 1; }

report=$(find target -name exports-report.txt -newermt '-5 minutes' 2>/dev/null | head -1)
[ -n "$report" ] || { echo "shim census agreement: the build wrote no exports-report.txt in the last five minutes"; exit 1; }
build_line=$(grep -m1 '^census ' "$report")
[ -n "$build_line" ] || { echo "shim census agreement: no census line in $report"; exit 1; }
echo "shim census agreement: build: $build_line"

row_out=$(python3 scripts/a5-data-symbols.py)
for line in $(grep -E '^a5 data symbols: (implemented by the shim|provided by the guest|answered by the host as a function|answered by the host as a data object|answered by nothing) ' <<< "$row_out" | tr ' ' '_'); do
  echo "shim census agreement: row: ${line//_/ }"
done

# The build's line is a list of "name N" fields, and it has grown once: `left to the host 345` became `left to the host
# 195, provided by this platform 150` when the Windows platform set arrived, and a reader that knew four names compared
# 195 against the row's 345 and reported a disagreement that was not one. `scripts/census-line.py` reads the fields by
# name, sums the host total from its parts, and refuses a field it does not know rather than dropping it
# (docs/DECISIONS.md entry 355).
python3 scripts/census-line.py --self-test

# Not `parsed=$(...)` followed by a `$?` test: under `set -e` the assignment exits the shell when the parser fails, so
# the test never runs and the row dies with nothing printed. The negative form captures the parser's own words and
# prints them (docs/DECISIONS.md entry 356).
if ! parsed=$(python3 scripts/census-line.py --line "$build_line" 2>&1); then
  echo "shim census agreement: the build's line has a field this row does not read: $parsed"
  echo "shim census agreement: the line was: $build_line"
  exit 1
fi
build_impl=$(sed -nE 's/^impl=([0-9]+)$/\1/p' <<< "$parsed")
build_guest=$(sed -nE 's/^guest=([0-9]+)$/\1/p' <<< "$parsed")
build_host_left=$(sed -nE 's/^host=([0-9]+)$/\1/p' <<< "$parsed")
build_host_platform=$(sed -nE 's/^platform=([0-9]+)$/\1/p' <<< "$parsed")
build_trap=$(sed -nE 's/^trap=([0-9]+)$/\1/p' <<< "$parsed")
build_host=$((build_host_left + build_host_platform))
echo "shim census agreement: the build's host total is $build_host_left + $build_host_platform = $build_host"

row_impl=$(sed -nE 's/^a5 data symbols: implemented by the shim ([0-9]+)$/\1/p' <<< "$row_out")
row_guest=$(sed -nE 's/^a5 data symbols: provided by the guest ([0-9]+)$/\1/p' <<< "$row_out")
row_host_f=$(sed -nE 's/^a5 data symbols: answered by the host as a function ([0-9]+)$/\1/p' <<< "$row_out")
row_host_d=$(sed -nE 's/^a5 data symbols: answered by the host as a data object ([0-9]+)$/\1/p' <<< "$row_out")
row_none=$(sed -nE 's/^a5 data symbols: answered by nothing ([0-9]+)$/\1/p' <<< "$row_out")

[ -n "$build_impl$build_guest$build_host$build_trap" ] || { echo "shim census agreement: the build's line could not be read"; exit 1; }
[ -n "$row_impl$row_guest$row_host_f$row_host_d$row_none" ] || { echo "shim census agreement: the row's lines could not be read"; exit 1; }

row_host=$((row_host_f + row_host_d))
mismatch=0
compare() {
  what=$1; build=$2; row=$3
  if [ "$build" = "$row" ]; then
    echo "shim census agreement: $what agrees at $build"
  else
    echo "shim census agreement: $what disagrees: the build says $build and the row says $row"
    mismatch=1
  fi
}
compare "implemented" "$build_impl" "$row_impl"
compare "provided by the guest" "$build_guest" "$row_guest"
compare "left to the host plus this platform" "$build_host" "$row_host"
compare "trapped" "$build_trap" "$row_none"

[ "$mismatch" = 0 ] || { echo "shim census agreement: the two classifications of the same 818 names do not agree"; exit 1; }
echo "shim census agreement: the build and the row classify the same 818 names the same way"
