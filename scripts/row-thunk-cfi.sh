#!/bin/bash
# Does a stack walk cross the thunk, and can it name the frames on both sides?
#
# Item 8 of A4: a thunk between two conventions has to leave frames an unwinder can walk, and the hazard the stage was
# defined around is a walk that stops at it. Here the host calls the guest, the guest calls back through the thunk, and
# the walk runs in the host function on the far side, so the frames below it are the thunk and the guest. The row fails
# unless the walk names both (docs/DECISIONS.md entry 432).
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
guest_src=fixtures/thunk/thunk-guest.c
so="$out/thunk-guest.so"
obj="$out/thunk-guest.o"
claims="$out/thunk-cfi-claims.txt"
failures=0
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "thunk-cfi: FAILED: $1"; failures=$((failures + 1)); }
frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}
print_frontier() { echo "thunk-cfi: frontier on $platform - $(frontier_text "$claims")"; }
trap print_frontier EXIT

# The row says on its own line why it cannot measure here, rather than leaving it to the gate's skip list
# (docs/DECISIONS.md entry 433).
require_linux "thunk cfi" "walks the stack with _Unwind_Backtrace from the host side of the thunk"
echo "thunk-cfi: this row is running on $host"
if ! build_output=$(bash scripts/build-elf-guest.sh "$guest_src" "$obj" "$so" 2>&1); then
  printf '%s\n' "$build_output" | sed 's/^/  /'
  claim "the guest could not be built on $host: $(printf '%s' "$build_output" | tr '\n' ' ' | cut -c1-300)"
  exit 1
fi
printf '%s\n' "$build_output" | sed 's/^/  /'
claim "the guest was built on $host"
# The tolerance is exercised: a run whose expected addresses are moved past it has to fail.
if shifted=$(THUNK_CFI_SHIFT_EXPECTED=5000 cargo run -q -p anyandroid-native --example thunk_cfi -- "$so" 2>&1); then
  printf '%s\n' "$shifted" | sed 's/^/  /'
  fail "the probe accepted a frame outside its tolerance, so the tolerance cannot fail"
  claim "the tolerance did not reject a frame past it on $host"
  exit 1
fi
case "$shifted" in
  *"outside the 4096 byte tolerance"*) echo "thunk-cfi: a frame outside the tolerance was rejected on $host" ;;
  *) fail "the shifted run failed for a reason other than the tolerance on $host" ;;
esac
claim "the tolerance rejected a frame past it, on $host"

output=$(cargo run -q -p anyandroid-native --example thunk_cfi -- "$so" 2>&1) && rc=0 || rc=$?
printf '%s\n' "$output" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  claim "the walk did not cross the thunk on $host"
  fail "the probe exited $rc on $host"
  exit 1
fi
case "$output" in
  *"the three counts are"*) claim "three walk counts in one run showed the registered table is what the walk used, on $host" ;;
  *) fail "the probe did not report three walk counts on $host" ;;
esac
case "$output" in
  *"registered the guest's own .eh_frame"*) claim "the guest's own .eh_frame was registered with the host's libgcc on $host" ;;
  *) fail "the probe registered no frame information on $host" ;;
esac
case "$output" in
  *"the walk crossed the thunk and named the guest frame, the thunk and the host function on the far side"*)
    claim "the walk crossed the thunk and named the frames on both sides on $host" ;;
  *) fail "the probe did not confirm the walk on $host" ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk-cfi: the walk crossed the thunk on $host"
