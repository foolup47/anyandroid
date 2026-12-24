#!/usr/bin/env bash
# A guest that links against the shim, not one that loads it with dlopen: the C runtime names have to resolve to the
# shim at link time and forward to the host from there. This is the shape a real guest has
# (docs/NATIVE_SHIM_PLAN.md, section 7).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim linked" "links a C fixture against the shim and runs the Linux binary"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# The build's output is captured and printed when it fails: build-shim.sh reports its failures on stdout, so a
# build sent to /dev/null reds with the reason gone (docs/DECISIONS.md entry 745).
shim_build=${TMPDIR:-/tmp}/row-shim-linked-shim-build.log
if ! bash scripts/build-shim.sh > "$shim_build" 2>&1; then
  echo "row-shim-linked: the shim did not build, and its own words are:"
  sed 's/^/  /' "$shim_build"
  exit 1
fi
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim linked: the shim was not built"; exit 1; }

# The C runtime must NOT be exported by the shim: the host answers it, and a shim that exports it interposes on the
# loader's own allocation path (measured: a guest linking a shim that exported malloc died at load).
exported=$(nm -D --defined-only "$shim" | awk '{print $3}')
for name in malloc calloc realloc free memcpy memmove memset memcmp strlen strcmp write read close; do
  if printf '%s\n' "$exported" | grep -x "$name" > /dev/null; then
    echo "shim linked: the shim exports $name, which the host already answers"
    exit 1
  fi
done
# And a name the host cannot answer must be the shim's, or the decision is only half taken.
for name in AAssetManager_open __android_log_print; do
  if ! printf '%s\n' "$exported" | grep -x "$name" > /dev/null; then
    echo "shim linked: the shim does not export $name, which the host cannot answer"
    exit 1
  fi
done

bin=$(mktemp); out=$(mktemp)
trap 'rm -f "$bin" "$out"' EXIT
cc -o "$bin" fixtures/shim/linked.c -L target/debug -lanyandroid_shim -Wl,-rpath,"$PWD/target/debug" -ldl || {
  echo "shim linked: the fixture did not build"; exit 1; }

set +e
"$bin" > "$out" 2>&1
rc=$?
set -e
if [ "$rc" != 0 ]; then
  echo "shim linked: the linked guest failed (exit $rc)"
  head -5 "$out"
  exit 1
fi
grep -q 'linked: a linked guest gets its C runtime from the host and the bionic names from the shim' "$out" || {
  echo "shim linked: the guest did not report the calls it made"; head -5 "$out"; exit 1; }
echo "shim linked: a linked guest runs, its malloc is the host's, and the bionic-only names are the shim's"
