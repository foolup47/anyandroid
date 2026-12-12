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
# The compiler is whatever scripts/elf-cc.sh finds that can produce an ELF: the host cc on Linux, and on Windows
# clang with an explicit linux-gnu target and lld, because MinGW's cc builds a PE and every row that reads this object
# refuses it (docs/DECISIONS.md entry 310).
DIR=${1:-target/loader-fixture}
mkdir -p "$DIR"
SRC=crates/loader/fixture/a1_fixture.c
OUT="$DIR/liba1fixture.so"
set +e
bash scripts/elf-cc.sh "$OUT" "$SRC" -shared -fPIC -nostdlib -O2 -Wl,-z,relro -Wl,--hash-style=sysv -Wl,--build-id=none > "$DIR/elf-cc.log" 2>&1
rc=$?
set -e
cat "$DIR/elf-cc.log"
if [ "$rc" = 3 ]; then
  echo "loader-fixture: skipped, no C compiler on this host can produce an ELF"
  exit 3
fi
[ "$rc" = 0 ] || { echo "loader-fixture: no compiler produced the object; see the log above"; exit 1; }
sed -n 's/^elf-cc: compiler //p' "$DIR/elf-cc.log" > "$DIR/loader-fixture-compiler.txt"
echo "loader-fixture: compiler $(cat "$DIR/loader-fixture-compiler.txt")"
echo "loader-fixture: $OUT $(wc -c <"$OUT") bytes sha256 $(sha256sum "$OUT" | cut -d' ' -f1)"
