#!/bin/bash
# Does a throw cross the thunk, and which frame catches it?
#
# Item 8's hazard: a guest that unwinds across a thunk. The host calls a C++ function compiled with exceptions, which calls
# the guest; the guest raises through libgcc; the unwinder walks the guest's frame with the table this row registers, then
# the frames between, until the C++ personality accepts and its landing pad runs. The negative control is the same run with
# the table deliberately not registered: the catch must not happen (docs/DECISIONS.md entry 436).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
host=$(uname -s 2>/dev/null || echo "unknown")
# A row whose result depends on which host ran it has to say which host that was, in its own output. This one reds on a
# builder host under g++ 11.4.0, 12.0.1 and 15.2.0 and passes on CI's runner with 15.2.0, and until this line existed nothing
# in the log distinguished them: the row printed the same lines either way, so the only way to tell a host red from a code red
# was to remember which machine produced the log (docs/DECISIONS.md entry 896).
cxx=$(command -v g++ 2>/dev/null || true)
cxx_version=$(if [ -n "$cxx" ]; then "$cxx" --version 2>/dev/null | head -1 || true; else echo "no g++ on PATH"; fi)
printf 'thunk throw: this row measured on %s, %s (%s)\n' "$(uname -s -m 2>/dev/null || echo unknown)" "${cxx:-no g++ on PATH}" "${cxx_version:-version unreadable}"
claims="$out/thunk-throw-claims.txt"
failures=0
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "thunk-throw: FAILED: $1"; failures=$((failures + 1)); }
frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}
print_frontier() { echo "thunk-throw: frontier on $platform - $(frontier_text "$claims")"; }
trap print_frontier EXIT

require_linux "thunk throw" "raises through libgcc's unwinder and catches in a C++ frame compiled with exceptions"
echo "thunk-throw: this row is running on $host"
if ! command -v g++ >/dev/null 2>&1; then
  fail "no C++ compiler on this host, so no catch frame can be built"
  claim "no C++ compiler on $host, so nothing was measured"
  exit 1
fi
cxx_version=$(g++ --version | head -1)
echo "thunk-throw: the catch object is built by $cxx_version"
claim "the catch object was built on $host by $cxx_version"
if ! build_output=$(bash scripts/build-elf-guest.sh fixtures/thunk/throw-guest.c "$out/throw-guest.o" "$out/throw-guest.so" 2>&1); then
  printf '%s\n' "$build_output" | sed 's/^/  /'
  claim "the guest could not be built on $host"
  exit 1
fi
printf '%s\n' "$build_output" | sed 's/^/  /'
if ! catch_output=$(g++ -std=c++17 -O0 -fPIC -shared -o "$out/catch.so" fixtures/thunk/catch.cpp 2>&1); then
  printf '%s\n' "$catch_output" | sed 's/^/  /'
  fail "the catch object did not build on $host"
  claim "the catch object did not build on $host"
  exit 1
fi
claim "the catch object was built on $host"

# The negative control: without the guest's frame table the catch must not happen.
# The control's own output is printed on both paths, so the line that shows the catch did not happen reaches the log
# (docs/DECISIONS.md entry 437).
control=$(THUNK_THROW_NO_REGISTER=1 cargo run -q -p anyandroid-native --example thunk_throw -- "$out/throw-guest.so" "$out/catch.so" 2>&1) && control_rc=0 || control_rc=$?
printf '%s\n' "$control" | sed 's/^/  /'
if [ "$control_rc" -eq 0 ]; then
  fail "the exception was caught with the guest's frame table not registered, so the registration is not what made it cross"
  claim "the negative control did not fail on $host"
  exit 1
fi
case "$control" in
  *"did not reach the C++ catch frame"*) echo "thunk-throw: without the guest's frame table the catch did not happen on $host" ;;
  *) fail "the negative control failed for a reason other than the missing catch on $host" ;;
esac
claim "without the guest's frame table the catch did not happen, on $host"

output=$(cargo run -q -p anyandroid-native --example thunk_throw -- "$out/throw-guest.so" "$out/catch.so" 2>&1) && rc=0 || rc=$?
printf '%s\n' "$output" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  fail "the probe exited $rc on $host"
  claim "the throw did not cross on $host"
  exit 1
fi
case "$output" in
  *"the exception crossed the guest's frame and the frames between, and the C++ frame caught it"*)
    claim "the throw crossed the guest's frame and the C++ frame caught it, on $host" ;;
  *) fail "the probe did not confirm the catch on $host" ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk-throw: the throw crossed the thunk and the C++ frame caught it on $host"
