#!/usr/bin/env bash
# Count the TLS relocations the measured app's x86_64 libraries carry, after proving the counter on three
# control objects (docs/DECISIONS.md entry 110).
#   scripts/tls-census.sh [APK]     default target/android-object/org.dolphinemu.dolphinemu_42460.apk
#
# Why: docs/PLAN-M6.md's A0 says the choice between setting the FS base per thread and intercepting
# __tls_get_addr is decided by counting relocations, and that this needs no spike. A count is only worth
# what the counter is worth, so three controls come first, one per TLS access model, each landing in the
# bucket its model predicts, and then the app is measured.
#
# The app is the measurement, and one app is not the population: the entry states what the count covers.
# The APK is fetched by scripts/android-object.sh, which runs before this row; nothing third-party is
# committed and this row reads the same pinned bytes.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=target/tls-census
APK=${1:-target/android-object/org.dolphinemu.dolphinemu_42460.apk}
# The pinned object is fetched and verified here rather than assumed to be on disk from an earlier row: a row that
# only passes because of the order the gate runs in fails on a cold runner (docs/DECISIONS.md entry 307).
if [ ! -f "$APK" ]; then
  bash scripts/android-object.sh > /dev/null || {
    echo "tls-census: could not fetch the pinned apk, so nothing is counted" >&2
    exit 1
  }
fi
[ -f "$APK" ] || {
  echo "tls-census: no apk at $APK after fetching it" >&2
  exit 1
}
mkdir -p "$DIR"
SRC=crates/native/tests/fixture/tls_census_control.c
# Built through scripts/elf-cc.sh so the row measures an ELF on every host: on Windows the host cc is MinGW and builds
# a PE, which the counter then refused with "not an ELF file" (docs/DECISIONS.md entry 310).
elf_build() {
  set +e
  bash scripts/elf-cc.sh "$1" "$SRC" "${@:2}"
  rc=$?
  set -e
  if [ "$rc" = 3 ]; then
    echo "tls-census: skipped, no C compiler on this host can produce an ELF, so the counter cannot be proved"
    exit 0
  fi
  [ "$rc" = 0 ] || { echo "tls-census: the control object $1 was not built; the compiler's error is above"; exit 1; }
}
elf_build "$DIR/libtls-initial-exec.so" -shared -fPIC -O2 -ftls-model=initial-exec
elf_build "$DIR/libtls-global-dynamic.so" -shared -fPIC -O2 -ftls-model=global-dynamic
# The third model is built as an executable, not a shared object: local-exec resolves the offset at link
# time, and a shared object would need an R_X86_64_TPOFF32 the linker refuses in one. What that build must
# show is the absence of a dynamic TLS relocation while the object plainly uses the thread pointer.
elf_build "$DIR/tls-local-exec" -no-pie -O2 -ftls-model=local-exec
python3 scripts/tls-census.py --expect initial-exec "$DIR/libtls-initial-exec.so"
python3 scripts/tls-census.py --expect global-dynamic "$DIR/libtls-global-dynamic.so"
python3 scripts/tls-census.py --expect local-exec "$DIR/tls-local-exec"
python3 scripts/tls-census.py --apk "$APK"
