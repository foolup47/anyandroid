#!/usr/bin/env bash
# The pthread objects are bionic-shaped: four bytes, and the operations are ours rather than glibc's. This row runs
# a fixture that allocates four bytes and uses it as a mutex, because a fixture that used glibc's object would test
# the wrong thing (docs/NATIVE_SHIM_SPIKE.md, 3.1).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim pthread" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-shim-pthread-shim-build.log
if ! bash scripts/build-shim.sh > "$shim_build" 2>&1; then
  echo "row-shim-pthread: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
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
