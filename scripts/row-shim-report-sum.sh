#!/usr/bin/env bash
# The exports report's own arithmetic must close. The census splits into four counts - implemented here, provided by
# the guest, left to the host, trapped here - and if they do not sum to the census then the report is describing a
# different name set than the one it read, which is how entry 276's table drifted from the code for two entries
# without anything failing (docs/DECISIONS.md entry 280).
#
# Three checks, because any one alone can be right while another is wrong: the header's four numbers sum to the census,
# the body's own lines counted by prefix agree with the header, and the check itself fails when it should - the last
# one run against a doctored copy of the report, so the row proves its own teeth on every run rather than once.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim report sum" "builds the shim as a Linux static library and sums a census whose host column comes from the host's own shared objects, so there is no host column to sum on Windows until the Windows census exists"
cd "$(dirname "$0")/.."

# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-shim-report-sum-shim-build.log
if ! bash scripts/build-shim.sh > "$shim_build" 2>&1; then
  echo "row-shim-report-sum: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
# The report is written by the shim's build script into its OUT_DIR, and which hash directory that is is cargo's
# answer, not a glob's (docs/DECISIONS.md entry 329).
out_dir=$(python3 scripts/cargo-artifact.py --out-dir anyandroid-shim -- cargo build -p anyandroid-shim) || {
  echo "report sum: cargo did not report a build-script output directory for anyandroid-shim; its own report is above"; exit 1; }
report=$out_dir/exports-report.txt
[ -f "$report" ] || { echo "report sum: no exports-report.txt was written in $out_dir"; exit 1; }
echo "report sum: the report read is $report"

check() {
  local path=$1 header census impl guest host trap sum
  header=$(head -1 "$path")
  census=$(printf '%s\n' "$header" | sed -n 's/^census \([0-9][0-9]*\) names:.*/\1/p')
  impl=$(printf '%s\n' "$header" | sed -n 's/.*implemented here \([0-9][0-9]*\),.*/\1/p')
  guest=$(printf '%s\n' "$header" | sed -n 's/.*provided by the guest \([0-9][0-9]*\),.*/\1/p')
  host=$(printf '%s\n' "$header" | sed -n 's/.*left to the host \([0-9][0-9]*\),.*/\1/p')
  trap=$(printf '%s\n' "$header" | sed -n 's/.*trapped here \([0-9][0-9]*\).*/\1/p')
  for v in "$census" "$impl" "$guest" "$host" "$trap"; do
    [ -n "$v" ] || { echo "report sum: the header did not carry four counts and a census: $header"; return 1; }
  done
  sum=$((impl + guest + host + trap))
  if [ "$sum" != "$census" ]; then
    echo "report sum: the four counts $impl + $guest + $host + $trap = $sum do not add up to the census $census"
    return 1
  fi
  # The body's name lines are exactly two fields ("host NAME"); the library lines are longer ("host library PATH:
  # read N names"), so the count is by field count and not by prefix alone.
  local b_impl b_guest b_host b_trap
  b_impl=$(awk '$1=="implemented" && NF==2' "$path" | wc -l)
  b_guest=$(awk '$1=="guest" && NF==2' "$path" | wc -l)
  b_host=$(awk '$1=="host" && NF==2' "$path" | wc -l)
  b_trap=$(awk '$1=="trap" && NF==2' "$path" | wc -l)
  if [ "$b_impl" != "$impl" ] || [ "$b_guest" != "$guest" ] || [ "$b_host" != "$host" ] || [ "$b_trap" != "$trap" ]; then
    echo "report sum: the body lines ($b_impl implemented, $b_guest guest, $b_host host, $b_trap trap) disagree with the header ($impl, $guest, $host, $trap)"
    return 1
  fi
  echo "report sum: census $census = implemented $impl + guest $guest + host $host + trap $trap, and the body lines agree"
}

# The header and the candidate lines are printed, so an entry quoting them is quoting this row's log.
head -1 "$report"
# Which guest's census this build classified. The census is per guest, so a report that does not say which guest it
# is about cannot be read against the right object.
guestline=$(sed -n 's/^census-guest \([a-z0-9_]*\)$/\1/p' "$report" | head -1)
[ -n "$guestline" ] || { echo "report sum: the report does not name the guest its census came from"; exit 1; }
echo "census-guest $guestline"
grep '^host library ' "$report" || true
check "$report"

# The mutation: the same report with its census one larger must fail, and must say which counts it compared.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
census=$(head -1 "$report" | sed -n 's/^census \([0-9][0-9]*\) names:.*/\1/p')
awk -v n="$census" 'NR==1{sub("census " n " names", "census " (n+1) " names")} {print}' "$report" > "$d/doctored.txt"
set +e
out=$(check "$d/doctored.txt")
rc=$?
set -e
if [ "$rc" = 0 ]; then
  echo "report sum: a report whose census disagrees with its own counts passed the check"
  exit 1
fi
printf '%s\n' "$out"
echo "report sum: the check fails on a report whose census disagrees, so it is not passing by construction"
