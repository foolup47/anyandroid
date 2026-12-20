#!/usr/bin/env bash
# The ANativeWindow surface: a window the host registers, read back, resized, refused, released, and a null refused.
#
# The window belongs to the host's window system, so it is a second registry with a second owner rather than a second
# meaning in the asset registry (docs/DECISIONS.md entry 354). This row registers a window through the shim, reads its
# geometry back, resizes it, checks that a zero geometry is refused, releases it, and checks that a released or null
# handle answers -1 rather than a plausible size.
#
# Linux-guarded: it builds a C harness and dlopens the shim to reach the surface from outside a guest.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim window" "builds a C harness and dlopens the shim to call the ANativeWindow surface from outside a guest"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /tmp/shim-window-build.log 2>&1 || { echo "shim window: the shim did not build"; tail -5 /tmp/shim-window-build.log; exit 1; }
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim window: no shim at $shim after the build"; exit 1; }

d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cc -o "$d/harness" scripts/shim-window-harness.c -ldl 2> "$d/cc.log" || { echo "shim window: the harness did not compile"; cat "$d/cc.log"; exit 1; }
set +e
out=$("$d/harness" "$PWD/$shim" 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "shim window: the harness failed"; exit 1; }

for line in \
  "harness: fromSurface answered null" \
  "harness: registered 640x480 format 1" \
  "harness: setBuffersGeometry answered 0, and the window is now 800x600 format 2" \
  "harness: setBuffersGeometry with a zero width answered -1" \
  "harness: after release the handle answers width -1" \
  "harness: the null window answers width -1"
do
  grep -qxF "$line" <<< "$out" || { echo "shim window: the harness did not say: $line"; exit 1; }
done
grep -qF "shim: ANativeWindow_fromSurface: a surface needs the JNI layer, which is not built yet" <<< "$out" ||
  { echo "shim window: fromSurface did not say why it answered null"; exit 1; }

echo "shim window: a registered window reports its geometry, takes a resize, refuses a zero one, and a released handle is refused"
