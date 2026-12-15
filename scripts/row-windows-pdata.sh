#!/bin/bash
# What are a Windows host's own frames described by?
#
# Item 10 of A4: on Windows our frames are .pdata and UNWIND_INFO, and a System V unwinder cannot read them. This row
# measures what there is to teach: on Windows it reads the probe's own image - the binary the product is built as - counts
# the RUNTIME_FUNCTION entries and decodes the first UNWIND_INFO headers. On a host with no .pdata it runs the negative
# path instead: an image without an exception directory has to be reported as having none
# (docs/DECISIONS.md entry 437).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/windows-pdata
mkdir -p "$out"
host=$(uname -s 2>/dev/null || echo "unknown")
claims="$out/claims.txt"
failures=0
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "windows pdata: FAILED: $1"; failures=$((failures + 1)); }
frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}
print_frontier() { echo "windows pdata: frontier on $platform - $(frontier_text "$claims")"; }
trap print_frontier EXIT

case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    echo "windows pdata: this row is running on $host"
    output=$(cargo run -q -p anyandroid-native --example windows_pdata 2>&1) && rc=0 || rc=$?
    printf '%s\n' "$output" | sed 's/^/  /'
    if [ "$rc" -ne 0 ]; then
      claim "the probe could not read its own image's exception directory on $host"
      fail "the probe exited $rc on $host"
      exit 1
    fi
    case "$output" in
      *"RUNTIME_FUNCTION entr"*) claim "the probe's own image carries a .pdata table on $host" ;;
      *) fail "the probe's own image reported no .pdata table on $host" ;;
    esac
    case "$output" in
      *"described by .pdata and UNWIND_INFO, which a System V unwinder does not read"*)
        claim "the probe named the description a System V unwinder cannot read, on $host" ;;
      *) fail "the probe did not name the frame description on $host" ;;
    esac
    ;;
  *)
    echo "windows pdata: this row is running on $host, which has no .pdata, so it exercises the negative path"
    image=target/windows-pe/image.exe
    if [ ! -f "$image" ]; then
      claim "no PE image on this host to run the negative path against"
      echo "windows pdata: skipped, needs a PE image and a Windows host to read a real .pdata table"
      exit 0
    fi
    output=$(cargo run -q -p anyandroid-native --example windows_pdata -- "$image" 2>&1) && rc=0 || rc=$?
    printf '%s\n' "$output" | sed 's/^/  /'
    if [ "$rc" -eq 0 ]; then
      fail "an image with no exception directory was reported as carrying one"
      claim "the negative path did not fail on $host"
      exit 1
    fi
    case "$output" in
      *"carries no exception directory"*) claim "an image with no exception directory was reported as having none, on $host" ;;
      *) fail "the negative path failed for another reason on $host" ;;
    esac
    ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "windows pdata: measured on $host"
