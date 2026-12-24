#!/usr/bin/env bash
# The stream table and the slot pool are one owner under one lock. A row that only ever runs single-threaded cannot see
# the window that used to exist between taking a pool slot and recording it, so this row calls the slot allocator from
# 64 threads released together by a barrier, then opens through fopen from the same 64, and counts what came back:
# distinct streams, distinct descriptors, every slot returned.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim stdio threads" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-shim-stdio-threads-shim-build.log
if ! bash scripts/build-shim.sh > "$shim_build" 2>&1; then
  echo "row-shim-stdio-threads: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim stdio threads: the shim was not built"; exit 1; }

bin=$(mktemp); out=$(mktemp)
trap 'rm -f "$bin" "$out"' EXIT
cc -pthread -o "$bin" fixtures/shim/stdio_threads.c -ldl || { echo "shim stdio threads: the fixture did not build"; exit 1; }

set +e
"$bin" "$shim" > "$out" 2>&1
rc=$?
set -e
if [ "$rc" != 0 ]; then
  echo "shim stdio threads: the fixture failed (exit $rc)"
  head -5 "$out"
  exit 1
fi
grep -q "stdio threads: 64 threads took a slot from the allocator at once in 20 rounds, every slot distinct and returned" "$out" || {
  echo "shim stdio threads: the allocator handed the same slot to two threads"; head -5 "$out"; exit 1; }
grep -q "stdio threads: 64 threads opened 64 streams at once in 20 rounds, every stream and every descriptor distinct" "$out" || {
  echo "shim stdio threads: the streams were not all distinct"; head -5 "$out"; exit 1; }
grep -q "stdio threads: free slots 64 before, 0 during, 64 after, and the open past the limit returned NULL with EMFILE" "$out" || {
  echo "shim stdio threads: the slot count did not come back"; head -5 "$out"; exit 1; }
echo "shim stdio threads: 64 threads took 64 streams from one pool under one lock, all distinct, all slots returned"
