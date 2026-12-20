#!/bin/bash
# Does a guest function called from our code receive every argument in its own position?
#
# Item 3 of A4 is the reverse of item 1: a Windows-convention caller entering a System V callee. The host owns this
# transition - it takes the pointer the loader gives it, casts it to a sysv64 function and calls it - so the mapping that
# has to hold is the host's placement against the guest's own frame, and the row prints that mapping from the host's side
# rather than assuming it (docs/DECISIONS.md entries 429 and 430).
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
claims="$out/thunk-reverse-claims.txt"
failures=0
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "thunk-reverse: FAILED: $1"; failures=$((failures + 1)); }
frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}
print_frontier() { echo "thunk-reverse: frontier on $host - $(frontier_text "$claims")"; }
trap print_frontier EXIT

echo "thunk-reverse: this row is running on $host"
if ! build_output=$(bash scripts/build-elf-guest.sh "$guest_src" "$obj" "$so" 2>&1); then
  printf '%s\n' "$build_output" | sed 's/^/  /'
  claim "the guest could not be built on $host: $(printf '%s' "$build_output" | tr '\n' ' ' | cut -c1-300)"
  exit 1
fi
printf '%s\n' "$build_output" | sed 's/^/  /'
claim "the guest was built on $host"

# The guard: a host that sends two arguments the wrong way round has to be rejected by the comparison, or the comparison
# cannot see a misplacement.
# The swapped probe's output is printed on both paths: on the reject path it carries the sentence that shows which
# argument was misplaced, and evidence that only appears when the guard fails to work is no evidence
# (docs/DECISIONS.md entry 431).
swapped=$(cargo run -q -p anyandroid-native --example thunk_reverse -- "$so" --swap 2>&1) && swapped_rc=0 || swapped_rc=$?
printf '%s\n' "$swapped" | sed 's/^/  /'
if [ "$swapped_rc" -eq 0 ]; then
  fail "the probe accepted a call with two arguments swapped, so its comparison cannot see a misplacement"
  claim "the guard did not fail on a swapped call on $host"
  exit 1
fi
case "$swapped" in
  *"FAILED: a1 held"*) echo "thunk-reverse: a call with a1 and a2 swapped was rejected on $host" ;;
  *) fail "the swapped call failed for a reason other than the misplaced argument on $host" ;;
esac
claim "the guard rejected a call with two arguments swapped, on $host"

output=$(cargo run -q -p anyandroid-native --example thunk_reverse -- "$so" 2>&1) && rc=0 || rc=$?
printf '%s\n' "$output" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  fail "the probe exited $rc on $host"
  claim "the probe exited $rc on $host"
  exit 1
fi
case "$output" in
  *"the host owns this transition"*) claim "the mapping was printed from the host's side on $host" ;;
  *) fail "the probe printed no host-side mapping on $host" ;;
esac
case "$output" in
  *"every argument the host placed arrived in the guest's own frame, across the thunk"*)
    claim "every argument arrived in the guest's own frame on $host" ;;
  *) fail "the probe did not confirm the guest's frame on $host" ;;
esac
case "$output" in
  *"thunk-variadic: al is the System V rule this call exercises"*)
    claim "the fixed-arity and variadic split was printed on $host" ;;
  *) fail "the probe printed no fixed-arity and variadic split on $host" ;;
esac
case "$output" in
  *"thunk-variadic: the variadic call carried three integers and a double through the thunk"*)
    claim "a variadic call carried three integers and a double through the thunk on $host" ;;
  *) fail "the variadic call did not carry its arguments on $host" ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk-reverse: every argument crossed into the guest's frame in its own position on $host"
