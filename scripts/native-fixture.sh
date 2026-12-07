#!/usr/bin/env bash
# Build the ELF shared objects the loader tests load. Not committed: this script and CI build them.
#   scripts/native-fixture.sh [DIR]     builds both objects into DIR (default target/native-fixture)
#
# Five objects, in three groups, because the loader is asked three different things: one object that
# defines everything it calls and reaches its thread-local through %fs, one that calls the host and
# reaches its thread-local through __tls_get_addr (docs/DECISIONS.md entry 85), and one that names a
# dependency in DT_NEEDED, imports versioned symbols and carries only the GNU hash table (entry 87).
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
  local src=$1 out=$2 hash=$3
  shift 3
  "$CC" -shared -fPIC -nostdlib -O2 \
    -Wl,--hash-style="$hash" -Wl,-z,notext -Wl,--build-id=none \
    "$src" "$@" -o "$out"
  echo "native-fixture: $out $(wc -c <"$out") bytes sha256 $(sha256sum "$out" | cut -d' ' -f1)"
}

build crates/native/tests/fixture/tls_fixture.c "$DIR/libtlsfixture.so" sysv -ftls-model=initial-exec
build crates/native/tests/fixture/undef_fixture.c "$DIR/libundef.so" sysv -ftls-model=global-dynamic

# The third group (docs/DECISIONS.md entry 87). Built --hash-style=gnu, which is what a real NDK-built
# object carries: DT_GNU_HASH and no DT_HASH at all. The stub is the link-time stand-in for the host's
# versioned symbols and is never loaded; it sits in its own directory so -ldep picks it and not the
# dependency the fixture really runs against, and it carries that dependency's soname so DT_NEEDED names
# the object that will answer at run time.
mkdir -p "$DIR/stub"
build crates/native/tests/fixture/dep_fixture.c "$DIR/libdep.so" gnu \
  -Wl,-soname,libdep.so
build crates/native/tests/fixture/host_stub.c "$DIR/stub/libdep.so" gnu \
  -Wl,--version-script=crates/native/tests/fixture/host_stub.map -Wl,-soname,libdep.so
build crates/native/tests/fixture/real_fixture.c "$DIR/libreal.so" gnu \
  -Wl,--version-script=crates/native/tests/fixture/real_fixture.map -Wl,-soname,libreal.so \
  -L"$DIR/stub" -ldep
