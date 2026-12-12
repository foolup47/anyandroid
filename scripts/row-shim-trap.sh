#!/usr/bin/env bash
# The trap is the mechanism that keeps this shim honest, so the trap itself is under test: an unimplemented call
# must print its own name and the address that called it and stop, and must never return a value
# (docs/NATIVE_SHIM_PLAN.md, section 7).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "shim trap" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /dev/null
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim trap: the shim was not built"; exit 1; }

out=$(mktemp); err=$(mktemp)
trap 'rm -f "$out" "$err"' EXIT

cc -o "$out" fixtures/shim/trap.c -ldl || {
  echo "shim trap: the fixture did not build"; exit 1; }

set +e
"$out" "$shim" > "$err" 2>&1
rc=$?
set -e
if [ "$rc" != 134 ]; then
  echo "shim trap: an unimplemented call did not abort (exit $rc)"
  head -5 "$err"
  exit 1
fi
grep -q '^stub called: AAssetManager_open$' "$err" || {
  echo "shim trap: the trap did not name the symbol"; head -5 "$err"; exit 1; }
grep -q '^caller: ' "$err" || {
  echo "shim trap: the trap did not name the caller"; head -5 "$err"; exit 1; }
if grep -q 'AAssetManager_open returned' "$err"; then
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
