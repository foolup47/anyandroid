#!/usr/bin/env bash
# Build the ELF shared objects the loader tests load. Not committed: this script and CI build them.
#   scripts/native-fixture.sh [DIR]     builds both objects into DIR (default target/native-fixture)
#
# Two objects, because the loader is asked two different things (docs/DECISIONS.md entry 85): one that
# defines everything it calls and reaches its thread-local through %fs, and one that calls the host and
# reaches its thread-local through __tls_get_addr.
#
# The compiler and each object's size and sha256 are printed, so an object quoted in a report can be
# attributed to the compiler that produced it (docs/DECISIONS.md entry 84): the local gate and the CI
# job do not build the same bytes, and a reader comparing the two needs to see why.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=${1:-target/native-fixture}
CC=${CC:-cc}
command -v "$CC" >/dev/null || {
  echo "native-fixture: no C compiler at $CC" >&2
  exit 1
}
mkdir -p "$DIR"
echo "native-fixture: compiler $(command -v "$CC") $("$CC" --version | head -1)"

build() {
  local src=$1 out=$2
  shift 2
  "$CC" -shared -fPIC -nostdlib -O2 \
    -Wl,--hash-style=sysv -Wl,-z,notext -Wl,--build-id=none \
    "$@" -o "$out" "$src"
  echo "native-fixture: $out $(wc -c <"$out") bytes sha256 $(sha256sum "$out" | cut -d' ' -f1)"
}

build crates/native/tests/fixture/tls_fixture.c "$DIR/libtlsfixture.so" -ftls-model=initial-exec
build crates/native/tests/fixture/undef_fixture.c "$DIR/libundef.so" -ftls-model=global-dynamic
