#!/usr/bin/env bash
# Build the object A1's acceptance lines are measured on (docs/PLAN-M6.md's A1, docs/DECISIONS.md entry 121).
#   scripts/loader-fixture.sh [DIR]     default target/loader-fixture
#
# Why the object is built here and not committed: it is an ELF64 x86_64 shared object, the machine that builds
# it is whatever `cc` is on the runner, and a binary in a bundle is a binary nobody can read in a diff. The
# source beside this script is the thing that is reviewed; this is the thing that is measured.
#
# Why -nostdlib: the loader has no bionic surface yet (A2 owns it), so a fixture that imported anything would be
# measuring a resolver that does not exist. The two imports it would otherwise need are refused by -nostdlib
# instead of being answered by a stub, which is the same rule docs/M5_BRIEF.md section 4 sets for a zero-returning
# shim.
#
# Why -z relro is passed rather than assumed: the acceptance row reports a RELRO page, and a compiler whose
# default changed would leave the row with nothing to report. The knob the claim depends on is pinned, the same
# way scripts/tls-gate-guest.sh pins its TLS dialect (docs/DECISIONS.md entry 112).
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=${1:-target/loader-fixture}
CC=${CC:-cc}
command -v "$CC" >/dev/null || {
  echo "loader-fixture: no C compiler at $CC" >&2
  exit 1
}
mkdir -p "$DIR"
COMPILER="$(command -v "$CC") $("$CC" --version | head -1)"
echo "loader-fixture: compiler $COMPILER"
printf '%s\n' "$COMPILER" > "$DIR/loader-fixture-compiler.txt"
SRC=crates/loader/fixture/a1_fixture.c
OUT="$DIR/liba1fixture.so"
"$CC" -shared -fPIC -nostdlib -O2 -Wl,-z,relro -Wl,--hash-style=sysv -Wl,--build-id=none \
  "$SRC" -o "$OUT"
echo "loader-fixture: $OUT $(wc -c <"$OUT") bytes sha256 $(sha256sum "$OUT" | cut -d' ' -f1)"
