#!/usr/bin/env bash
# Build the guest object the TLS gate loads, and prove it carries the three access kinds the gate claims
# (docs/DECISIONS.md entry 112).
#   scripts/tls-gate-guest.sh [DIR]     default target/native-fixture, so the artifact the Windows job
#                                       downloads carries it beside the loader's own fixtures
#
# Why the object is built here and not on the Windows runner: it has to be an ELF64 x86_64 shared object,
# and the runner that runs the gate is Windows. The Linux job builds it, the artifact carries it, and the
# Windows job loads it, which is the same path every other object in this workflow takes.
#
# Why the census runs over it: the gate's claim is that each of the three ways a guest reaches its thread
# pointer is covered and named, so the object is measured before it is loaded. The coverage line below is
# the one an entry quotes, and it carries no counts: how many relocations a compiler emits for these
# accesses is the compiler's business, and a line that moves between the machine that cut a bundle and the
# runner that checks it is prose, not a quote (docs/DECISIONS.md entry 111).
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=${1:-target/native-fixture}
CC=${CC:-cc}
command -v "$CC" >/dev/null || {
  echo "tls-gate-guest: no C compiler at $CC" >&2
  exit 1
}
mkdir -p "$DIR"
COMPILER="$(command -v "$CC") $("$CC" --version | head -1)"
echo "tls-gate-guest: compiler $COMPILER"
printf '%s\n' "$COMPILER" > "$DIR/tls-gate-compiler.txt"
SRC=spike/fsgate/guest/tls_gate_guest.c
OUT="$DIR/libtlsgate.so"
# -fstack-protector-strong is what puts the canary read in the object; -nostdlib keeps it to the two
# imports the loader has to answer, __tls_get_addr and __stack_chk_fail.
#
# -mtls-dialect=gnu is pinned, not left to the compiler's default: under the other dialect the
# general-dynamic access is a TLSDESC descriptor rather than a __tls_get_addr call, so the object would
# carry no DTPMOD64/DTPOFF64 pair and the coverage check would fail on the runner for a reason that has
# nothing to do with the gate (docs/DECISIONS.md entry 112). The knob the claim depends on is pinned.
"$CC" -shared -fPIC -nostdlib -O2 -fstack-protector-strong -mtls-dialect=gnu \
  -Wl,--hash-style=sysv -Wl,--build-id=none "$SRC" -o "$OUT"
echo "tls-gate-guest: $OUT $(wc -c <"$OUT") bytes sha256 $(sha256sum "$OUT" | cut -d' ' -f1)"
python3 scripts/tls-census.py --expect guest "$OUT"
echo "tls-gate-guest: coverage: an initial-exec access, the general-dynamic pair, the canary and __tls_get_addr: ok"
