#!/usr/bin/env bash
# The trap is the mechanism that keeps this shim honest, so the trap itself is under test: an unimplemented call
# must print its own name and the address that called it and stop, and must never return a value
# (docs/NATIVE_SHIM_PLAN.md, section 7).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim trap" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-shim-trap-shim-build.log
if ! bash scripts/build-shim.sh > "$shim_build" 2>&1; then
  echo "row-shim-trap: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim trap: the shim was not built"; exit 1; }

out=$(mktemp); err=$(mktemp)
trap 'rm -f "$out" "$err"' EXIT

cc -o "$out" fixtures/shim/trap.c -ldl || {
  echo "shim trap: the fixture did not build"; exit 1; }

# The name is taken from the build's own trap list, not compiled in: a name written here stops being trapped the day
# its group is implemented, and the row would then test an implemented function and call it a trap (entry 352).
report=$(find target -name exports-report.txt -newermt '-10 minutes' 2>/dev/null | head -1)
[ -n "$report" ] || { echo "shim trap: the build wrote no exports-report.txt to read the trap list from"; exit 1; }
symbol=$(grep -m1 '^trap ' "$report" | awk '{print $2}')
[ -n "$symbol" ] || { echo "shim trap: the build's trap list is empty, so there is no trap to test"; exit 1; }
echo "shim trap: the symbol under test is $symbol, taken from the build's own trap list"

set +e
"$out" "$shim" "$symbol" > "$err" 2>&1
rc=$?
set -e
if [ "$rc" != 134 ]; then
  echo "shim trap: an unimplemented call did not abort (exit $rc)"
  head -5 "$err"
  exit 1
fi
grep -qxF "stub called: $symbol" "$err" || {
  echo "shim trap: the trap did not name the symbol"; head -5 "$err"; exit 1; }
grep -q '^caller: ' "$err" || {
  echo "shim trap: the trap did not name the caller"; head -5 "$err"; exit 1; }
if grep -q "$symbol returned" "$err"; then
  echo "shim trap: the unimplemented call returned, so the trap is not a trap"
  exit 1
fi
caller=$(grep -m1 '^caller: ' "$err")
echo "shim trap: an unimplemented symbol aborts with its own name and its caller's frame, exit 134"
echo "shim trap: $caller"

# A stream this shim does not own must trap too: guessing a descriptor would be a plausible wrong value.
out2=$(mktemp); err2=$(mktemp)
trap 'rm -f "$out" "$err" "$out2" "$err2"' EXIT
cc -o "$out2" fixtures/shim/stdio.c -ldl || { echo "shim trap: the stdio fixture did not build"; exit 1; }
set +e
"$out2" "$shim" foreign > "$err2" 2>&1
rc2=$?
set -e
if [ "$rc2" != 134 ]; then
  echo "shim trap: a foreign stream did not trap (exit $rc2)"
  head -5 "$err2"
  exit 1
fi
grep -q 'stream not owned by this shim' "$err2" || {
  echo "shim trap: a foreign stream did not say why it stopped"; head -5 "$err2"; exit 1; }
echo "shim trap: a stream the shim does not own stops rather than being guessed at, exit 134"
