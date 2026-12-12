#!/usr/bin/env bash
# The stream a guest writes to is the object this shim exports, not a host FILE*: that is the measurement that
# decided the stdio design (docs/NATIVE_SHIM_SPIKE.md, 3.3), so the row asserts it rather than describing it.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "shim stdio" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /dev/null
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim stdio: the shim was not built"; exit 1; }

bin=$(mktemp); out=$(mktemp)
trap 'rm -f "$bin" "$out"' EXIT
cc -o "$bin" fixtures/shim/stdio.c -ldl || { echo "shim stdio: the fixture did not build"; exit 1; }

set +e
"$bin" "$shim" > "$out" 2>&1
rc=$?
set -e
if [ "$rc" != 0 ]; then
  echo "shim stdio: the fixture failed (exit $rc)"
  head -5 "$out"
  exit 1
fi
grep -q "stdio: 64 streams held at once, the next fopen returned NULL with EMFILE, and a closed slot came back" "$out" || {
  echo "shim stdio: the fopen limit is not the one the table records"; head -5 "$out"; exit 1; }
grep -q "stdio: a guest's write to the shim's stderr reached descriptor 2" "$out" || {
  echo "shim stdio: the write did not reach descriptor 2"; head -5 "$out"; exit 1; }
echo "shim stdio: the shim's stderr is not glibc's, it is __sF[2], it names descriptor 2, and a write through it lands there"
echo "shim stdio: fopen holds 64 streams at once and returns NULL with EMFILE for the 65th"
