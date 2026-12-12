#!/usr/bin/env bash
# The pthread objects are bionic-shaped: four bytes, and the operations are ours rather than glibc's. This row runs
# a fixture that allocates four bytes and uses it as a mutex, because a fixture that used glibc's object would test
# the wrong thing (docs/NATIVE_SHIM_SPIKE.md, 3.1).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "shim pthread" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /dev/null
shim=target/debug/libanyandroid_shim.so
[ -f target/debug/libanyandroid_shim.so ] || { echo "shim pthread: the shim was not built"; exit 1; }

bin=$(mktemp); out=$(mktemp)
trap 'rm -f "$bin" "$out"' EXIT
cc -o "$bin" fixtures/shim/pthread.c -ldl || {
  echo "shim pthread: the fixture did not build"; exit 1; }

set +e
"$bin" "$shim" > "$out" 2>&1
rc=$?
set -e
if [ "$rc" != 0 ]; then
  echo "shim pthread: the fixture failed (exit $rc)"
  head -5 "$out"
  exit 1
fi
grep -q 'four-byte mutex locks, refuses a second lock with EBUSY, unlocks, and its attributes round-trip' "$out" || {
  echo "shim pthread: the fixture did not report the behaviour it checked"; head -5 "$out"; exit 1; }
echo "shim pthread: a four-byte mutex locks, refuses a second lock with EBUSY, unlocks, and its attributes round-trip"
