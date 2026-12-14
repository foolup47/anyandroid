#!/bin/bash
# Does a guest run on a Windows host?
#
# A4 is the System V to Windows thunks, and every Windows row in this gate before this one builds or reads: none runs a
# guest. This row builds the guest on the host that runs it, loads it there, calls into it there, and prints which host did
# each of those three things, because that sentence is what a reader needs before believing a Windows claim
# (docs/DECISIONS.md entry 422).
#
# The guest is an ELF object with no imports (fixtures/thunk/windows-guest.c): the loader maps ELF on either host, and the
# fixture is deliberately two integers and a pointer so that what fails, if anything fails, is the boundary rather than the
# guest. The frontier line prints whatever the run established and where it stopped; a run that cannot build or cannot load
# is red with that line, never an empty section.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_windows "windows guest" "builds an ELF guest on this host, loads it and calls into it, which needs a Windows host to be the measurement it claims"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
host=$(uname -s 2>/dev/null || echo "unknown")
claims="$out/windows-guest-claims.txt"
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
failures=()
fail() { failures+=("$1"); echo "windows guest: FAILED: $1"; }
print_frontier() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$claims" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  echo "windows guest: frontier on $host - $text"
}
trap print_frontier EXIT
echo "windows guest: this row is running on $host, and every step below runs on this host"

# The guest is built here, by this host's compiler, which is the point of the row: a prebuilt object would prove that a
# loader can load someone else's object, not that a guest built for this host runs on it.
if ! command -v clang >/dev/null 2>&1; then
  fail "no clang on this host, so the guest cannot be built here and nothing about the boundary is measured"
  echo "windows guest: install clang, or say in the entry that this host cannot build an ELF guest"
  exit 1
fi
if ! clang --target=x86_64-unknown-linux-gnu -nostdlib -shared -fPIC -o "$out/windows-guest.so" fixtures/thunk/windows-guest.c; then
  fail "clang on this host could not build the ELF guest from fixtures/thunk/windows-guest.c"
  exit 1
fi
claim "the guest was built on $host by clang ($(stat -c %s "$out/windows-guest.so" 2>/dev/null || wc -c < "$out/windows-guest.so") bytes)"
echo "windows guest: built $out/windows-guest.so on $host"

# The host half is built and run here too, so the log says which host loaded the object and which host made the calls.
output=$(cargo run -q -p anyandroid-native --example windows_guest -- "$out/windows-guest.so" 2>&1) && rc=0 || rc=$?
printf '%s\n' "$output" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  fail "the probe exited with status $rc on $host, and its output above says where it stopped"
  exit 1
fi
case "$output" in
  *"the guest loaded on this host"*) claim "the guest loaded on $host" ;;
  *) fail "the probe did not report a load on $host"; exit 1 ;;
esac
case "$output" in
  *"guest_sum(2, 40) returned 42"*) claim "guest_sum returned 42 on $host" ;;
  *) fail "guest_sum did not return 42 on $host, so the call across the boundary did not carry the arguments or the answer"; exit 1 ;;
esac
case "$output" in
  *"guest_deref(&7) returned 7"*) claim "guest_deref returned 7 on $host" ;;
  *) fail "guest_deref did not return 7 on $host, so a pointer did not survive the boundary"; exit 1 ;;
esac
if [ "${#failures[@]}" -gt 0 ]; then
  exit 1
fi
echo "windows guest: the guest was built on $host, loaded on $host, and both calls returned what the guest computes"
