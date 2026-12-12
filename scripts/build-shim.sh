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
static=target/debug/libanyandroid_shim.a
# The missing-artifact case says so here, in the script that knows the path and the target, rather than leaving a
# bare `ls` error from a caller that sent this script's stdout to /dev/null: a reader who saw only that error went
# looking in the row for a fault that was in this line (docs/DECISIONS.md entry 324).
[ -f "$static" ] || { echo "build-shim: the crate produced no static library at $static for the ${CARGO_BUILD_TARGET:-host} target; the cargo build's own output is above"; exit 1; }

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

# One limit, one owner: the pool is the shim's own static array in stdio.rs, and the row that proves the limit reads
# its expectation from the fixture. If the two numbers drift, the row tests a different number than the shim holds.
pool_rs=$(sed -n 's/^const SHIM_FOPEN_POOL: usize = \([0-9]*\);$/\1/p' crates/shim/src/stdio.rs)
pool_fx=$(sed -n 's/^[[:space:]]*enum { LIMIT = \([0-9]*\) };$/\1/p' fixtures/shim/stdio.c)
if [ "$pool_rs" != "$pool_fx" ] || [ -z "$pool_rs" ]; then
  echo "build-shim: the fopen pool is $pool_rs in stdio.rs and the stdio fixture expects $pool_fx; one limit, one number"
  exit 1
fi

echo "build-shim: guest $guest, $out, fopen pool $pool_rs (owned in the shim)"
