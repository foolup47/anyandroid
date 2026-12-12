#!/usr/bin/env bash
# Link the shim. The crate builds a static library and this script links the shared object, because the final link
# needs two things a Rust cdylib will not give: bionic's `LIBC` version node, and the C aliases that carry it. A
# cdylib passes its own --version-script and a second one from the crate does not apply
# (docs/NATIVE_SHIM_PLAN.md, section 6b).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

guest=${SHIM_GUEST:-luanti}
export SHIM_GUEST="$guest"
out=${1:-target/debug/libanyandroid_shim.so}
mkdir -p "$(dirname "$out")" target/shim-build

cargo build -q -p anyandroid-shim
static=$(ls -t target/debug/libanyandroid_shim.a | head -1)
[ -f "$static" ] || { echo "build-shim: the crate produced no static library"; exit 1; }

objdir=$(mktemp -d)
trap 'rm -rf "$objdir"' EXIT
cc -O2 -fPIC -c -o "$objdir/versions.o" crates/shim/c/versions.c
cc -O2 -fPIC -c -o "$objdir/fortify.o" crates/shim/c/fortify.c
# The versioned alias set is generated from the requirement list by scripts/shim-versions.py, with the precedence the plan states:
# implemented beats forwarded beats trapped, and every required name ends up at bionic's node exactly once.
python3 scripts/shim-versions.py
cc -O2 -fPIC -c -o "$objdir/versions_gen.o" target/shim-build/versions_gen.c

cc -shared -o "$out" \
  -Wl,--whole-archive "$static" -Wl,--no-whole-archive \
  "$objdir/versions.o" "$objdir/fortify.o" "$objdir/versions_gen.o" \
  -Wl,--version-script=crates/shim/c/libc.map \
  -ldl -lm -lpthread -lrt

echo "build-shim: guest $guest, $out"
