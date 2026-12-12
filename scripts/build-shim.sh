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

# One limit, two languages: the C pool and the Rust table must agree, or a guest gets a stream the table cannot record.
pool_c=$(sed -n 's/^#define SHIM_FOPEN_POOL \([0-9]*\)$/\1/p' crates/shim/c/versions.c)
pool_rs=$(sed -n 's/^const SHIM_FOPEN_POOL: usize = \([0-9]*\);$/\1/p' crates/shim/src/stdio.rs)
if [ "$pool_c" != "$pool_rs" ] || [ -z "$pool_c" ]; then
  echo "build-shim: the fopen pool is $pool_c in versions.c and $pool_rs in stdio.rs; one limit, one number"
  exit 1
fi

echo "build-shim: guest $guest, $out, fopen pool $pool_c"
