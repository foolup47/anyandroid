#!/usr/bin/env bash
# The four ZSTD trace hooks: reached, answering 0, and counted - not trapped, and not forwarded to a host that has none.
#
# ZSTD_trace_* are hooks libzstd calls and the application defines; a program that does not want tracing leaves them
# doing nothing. So the shim implements them as "tracing is not installed" and counts the calls, which is how the row can
# show they were reached rather than assuming it (docs/DECISIONS.md entry 360).
#
# Linux-guarded: it builds a C harness and dlopens the shim to reach the hooks from outside a guest.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim zstd trace" "builds a C harness and dlopens the shim to call the trace hooks from outside a guest"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# The declarations are checked against the pinned header before anything calls them: a callback with the wrong arity
# corrupts the guest's stack the first time libzstd calls it (entry 363).
python3 scripts/zstd-prototypes.py --strict || { echo "shim zstd trace: the declarations do not match the pinned header"; exit 1; }

bash scripts/build-shim.sh > /tmp/shim-zstd-build.log 2>&1 || { echo "shim zstd trace: the shim did not build"; tail -5 /tmp/shim-zstd-build.log; exit 1; }
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim zstd trace: no shim at $shim after the build"; exit 1; }

d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cc -o "$d/harness" scripts/shim-zstd-trace-harness.c -ldl 2> "$d/cc.log" || { echo "shim zstd trace: the harness did not compile"; cat "$d/cc.log"; exit 1; }
set +e
out=$("$d/harness" "$PWD/$shim" 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "shim zstd trace: the harness failed"; exit 1; }

grep -qxF "harness: the two begins answered 0 0 and the two ends returned nothing" <<< "$out" ||
  { echo "shim zstd trace: a hook answered something other than the header says"; exit 1; }
grep -qxF "harness: the shim counted 4 hook(s) reached: 1 1 1 1" <<< "$out" ||
  { echo "shim zstd trace: the hooks were not all reached exactly once"; exit 1; }

echo "shim zstd trace: the four hooks are the shim's own, answer 0, and are counted as reached"
