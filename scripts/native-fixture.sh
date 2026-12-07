#!/usr/bin/env bash
# Build the ELF shared object the loader test loads. Not committed: this script and CI build it.
#   scripts/native-fixture.sh [OUT]     prints the path
# A C compiler is needed (cc). On Windows the object is built on the Linux job and handed over as an
# artifact, because an ELF object needs a compiler that emits ELF (docs/DECISIONS.md entry 82).
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${1:-target/native-fixture/libtlsfixture.so}
CC=${CC:-cc}
command -v "$CC" >/dev/null || { echo "native-fixture: no C compiler at $CC" >&2; exit 1; }
mkdir -p "$(dirname "$OUT")"
"$CC" -shared -fPIC -nostdlib -O2 -ftls-model=initial-exec \
  -Wl,--hash-style=sysv -Wl,-z,notext -Wl,--build-id=none \
  -o "$OUT" crates/native/tests/fixture/tls_fixture.c
echo "$OUT"
