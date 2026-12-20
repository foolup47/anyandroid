#!/usr/bin/env bash
# Segment mapping and relocation application for a repo-owned AArch64 fixture (docs/DECISIONS.md entry 187).
#
# There is no AArch64 linker on this host - GNU ld here has only the x86_64 emulations and there is no lld - so
# fixtures/arm64/elf/make.py writes the fixture's ELF itself: two PT_LOAD segments, a code segment whose first
# function returns 42, a data segment holding the dynamic tables, and three relocations, one of each kind this
# loader applies or defers.
#
# What this row proves: our own loader maps both segments at their virtual addresses, fills the relative slot
# with the base plus its addend, fills the absolute slot with the address of the symbol the object defines,
# leaves the slot whose symbol the object does not define untouched and counts it as deferred, and reads the
# fixture's code words back. What it does not do: execute them.
#
# The same run re-reads the APK's ARM64 library, so the parser numbers from entry 186 are still the ones this
# tree produces, and asks the x86_64-only entry point to refuse the fixture by machine.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "elf-image" "maps an ELF object built by the host toolchain"
cd "$(dirname "$0")/.."
bash scripts/android-object.sh > /dev/null || { echo "row-elf-image: could not fetch the pinned apk" >&2; exit 1; }
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
DIR=target/elf-image
mkdir -p "$DIR"
python3 fixtures/arm64/elf/make.py "$DIR/fixture.so"
cargo build -q -p anyandroid-loader --example elfload --example elfdump
./target/debug/examples/elfload "$DIR/fixture.so" | tee "$DIR/ours.txt"

status=0
check() {
  if grep -qx "$1" "$DIR/ours.txt"; then
    echo "elf-image: $2"
  else
    echo "elf-image: expected [$1], which is not what the run printed"
    status=1
  fi
}
check "mapped 12288 bytes at base 0x0" "both loadable segments mapped at their virtual addresses, 0x3000 bytes"
check "relocations relative 1 absolute 1 deferred 1" "one relative and one absolute applied, one deferred for a symbol this object does not define"
check "slot 0x2000 = 0x0000000000001000" "the relative slot holds the base plus its addend"
check "slot 0x2008 = 0x0000000000000000" "the absolute slot holds the address of answer, which is the base"
check "slot 0x2010 = 0x0000000000000000" "the deferred slot was left exactly as the file had it"
check "word 0 at 0x0 = 0x52800540" "the code segment's first word is mov w0, #42"
check "word 1 at 0x4 = 0xd65f03c0" "the code segment's second word is ret"
if [ "$status" -ne 0 ]; then
  exit 1
fi

set +e
./target/debug/examples/elfdump --strict "$DIR/fixture.so" > "$DIR/strict.txt" 2>&1
strict_status=$?
set -e
cat "$DIR/strict.txt"
if [ "$strict_status" -eq 0 ] || ! grep -q 'Machine(183)' "$DIR/strict.txt"; then
  echo "elf-image: the x86_64-only entry point did not refuse the fixture by machine"
  exit 1
fi
echo "elf-image: the x86_64-only entry point still refuses it, Machine(183)"

APK=${1:-target/android-object/org.dolphinemu.dolphinemu_42460.apk}
if [ -f "$APK" ]; then
  python3 - "$APK" "$DIR/libmain.so" <<'PY'
import sys, zipfile
apk, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    open(out, "wb").write(z.read("lib/arm64-v8a/libmain.so"))
PY
  ./target/debug/examples/elfdump "$DIR/libmain.so" > "$DIR/libmain.txt"
  if ! grep -qx 'symbols 3438 undefined 348' "$DIR/libmain.txt" || ! grep -qx 'relocations 36231' "$DIR/libmain.txt"; then
    echo "elf-image: the APK's ARM64 library no longer parses to the numbers entry 186 recorded:"
    cat "$DIR/libmain.txt"
    exit 1
  fi
  echo "elf-image: the APK's ARM64 library still parses to 3438 symbols (348 undefined) and 36231 relocations"
fi
