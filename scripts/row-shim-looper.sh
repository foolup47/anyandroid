#!/usr/bin/env bash
# The ALooper surface: a per-thread looper, a timeout that really waits, and an infinite wait refused rather than hung.
#
# The census carries three ALooper names and no ALooper_addFd, so a guest can only poll for a timeout. The shim
# implements exactly that: prepare is per-thread and stable, forThread answers null before it, a poll waits its timeout
# and answers ALOOPER_POLL_TIMEOUT with no event, and an infinite wait is refused with ALOOPER_POLL_ERROR and a line
# instead of blocking forever (docs/DECISIONS.md entry 358).
#
# Linux-guarded: it builds a C harness and dlopens the shim to reach the surface from outside a guest.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim looper" "builds a C harness and dlopens the shim to call the ALooper surface from outside a guest"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /tmp/shim-looper-build.log 2>&1 || { echo "shim looper: the shim did not build"; tail -5 /tmp/shim-looper-build.log; exit 1; }
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim looper: no shim at $shim after the build"; exit 1; }

d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cc -o "$d/harness" scripts/shim-looper-harness.c -ldl 2> "$d/cc.log" || { echo "shim looper: the harness did not compile"; cat "$d/cc.log"; exit 1; }
set +e
out=$("$d/harness" "$PWD/$shim" 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "shim looper: the harness failed"; exit 1; }

grep -qxF "harness: before prepare, forThread answered null" <<< "$out" ||
  { echo "shim looper: a looper existed before prepare"; exit 1; }
grep -qxF "harness: prepare answered the same looper twice, and forThread agrees: yes" <<< "$out" ||
  { echo "shim looper: prepare is not per-thread and stable"; exit 1; }
# The number is carried, not wildcarded: the harness requires at least the requested 120 ms, and the row says so too,
# so a harness that stopped checking would not leave the row quietly passing (entry 359).
grep -qE '^harness: pollOnce\(120\) answered -3 after (1[2-9][0-9]|[2-9][0-9]{2,}) ms, fd -1, events 0, data null$' <<< "$out" ||
  { echo "shim looper: the poll did not time out after at least its 120 ms with no event"; exit 1; }
grep -qxF "harness: pollOnce(-1) answered -4" <<< "$out" ||
  { echo "shim looper: an infinite wait was not refused"; exit 1; }
grep -qF "shim: ALooper_pollOnce: an infinite wait was refused, because this shim registers no event source" <<< "$out" ||
  { echo "shim looper: the refusal did not say why"; exit 1; }

echo "shim looper: a per-thread looper, a poll that waits its timeout with no event, and an infinite wait refused with a reason"
