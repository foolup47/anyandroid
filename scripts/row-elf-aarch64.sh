#!/usr/bin/env bash
# The AArch64 side of our own ELF reader (docs/DECISIONS.md entry 186).
#
# crates/loader/src/elf.rs used to refuse any e_machine but 62, so our own loader could not read a single ARM64
# library - not the ones inside the pinned APK, not the fixtures the ARM64 rungs use. This row reads one for
# real: lib/arm64-v8a/libmain.so out of the same pinned APK the TLS census reads, parsed by our own code and
# compared, field by field, against `llvm-readelf` on the same bytes.
#
# Parsing is kept separate from loading and executing. `Object::parse` still accepts x86_64 only and every
# caller that maps or runs a file keeps using it, which this row checks by asking the strict entry point to
# refuse the ARM64 file by name.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "elf-aarch64" "reads an ELF object with the host toolchain"
cd "$(dirname "$0")/.."
bash scripts/android-object.sh > /dev/null || { echo "row-elf-aarch64: could not fetch the pinned apk" >&2; exit 1; }
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
. scripts/llvm-tool.sh
readelf=$(llvm_tool llvm-readelf) || exit 1
DIR=target/elf-aarch64
APK=${1:-target/android-object/org.dolphinemu.dolphinemu_42460.apk}
[ -f "$APK" ] || {
  echo "elf-aarch64: no apk at $APK; scripts/android-object.sh fetches it and this row reads the pinned bytes"
  exit 1
}
mkdir -p "$DIR"
python3 - "$APK" "$DIR/libmain.so" <<'PY'
import sys, zipfile
apk, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    data = z.read("lib/arm64-v8a/libmain.so")
open(out, "wb").write(data)
print("elf-aarch64: lib/arm64-v8a/libmain.so from the pinned apk, %d bytes sha256 %s"
      % (len(data), __import__("hashlib").sha256(data).hexdigest()))
PY

cargo build -q -p anyandroid-loader --example elfdump
"$DIR/elfdump" "$DIR/libmain.so" > "$DIR/ours.txt" 2>&1 || ./target/debug/examples/elfdump "$DIR/libmain.so" > "$DIR/ours.txt"
cat "$DIR/ours.txt"

machine=$(awk '$1=="machine"{print $2}' "$DIR/ours.txt")
segments=$(awk '$1=="segments"{print $2}' "$DIR/ours.txt")
loads=$(awk '$1=="segments"{print $4}' "$DIR/ours.txt")
symbols=$(awk '$1=="symbols"{print $2}' "$DIR/ours.txt")
undefined=$(awk '$1=="symbols"{print $4}' "$DIR/ours.txt")
relocations=$(awk '$1=="relocations"{print $2}' "$DIR/ours.txt")
needed=$(awk '$1=="needed"{$1="";$2="";print}' "$DIR/ours.txt" | sed 's/^ *//')

headers=$("$readelf" -l "$DIR/libmain.so" | sed -n 's/There are \([0-9]*\) program headers.*/\1/p')
want_loads=$("$readelf" -l "$DIR/libmain.so" | grep -c '^  LOAD')
want_symbols=$("$readelf" -s "$DIR/libmain.so" | grep -cE '^ +[0-9]+:')
want_undefined=$("$readelf" -s "$DIR/libmain.so" | grep -c ' UND ')
want_relocations=$("$readelf" -r "$DIR/libmain.so" | grep -c 'R_AARCH64')
want_needed=$("$readelf" -d "$DIR/libmain.so" | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p' | tr '\n' ' ' | sed 's/ *$//')

echo "elf-aarch64: readelf says $headers program headers, $want_loads of them LOAD, $want_symbols symbols, $want_undefined undefined, $want_relocations AArch64 relocations"
status=0
[ "$machine" = "aarch64" ] || { echo "elf-aarch64: the machine read as $machine"; status=1; }
[ "$segments" = "$headers" ] || { echo "elf-aarch64: $segments program headers against readelf's $headers"; status=1; }
[ "$loads" = "$want_loads" ] || { echo "elf-aarch64: $loads LOAD segments against readelf's $want_loads"; status=1; }
[ "$symbols" = "$want_symbols" ] || { echo "elf-aarch64: $symbols symbols against readelf's $want_symbols"; status=1; }
[ "$undefined" = "$want_undefined" ] || { echo "elf-aarch64: $undefined undefined symbols against readelf's $want_undefined"; status=1; }
[ "$relocations" = "$want_relocations" ] || { echo "elf-aarch64: $relocations relocations against readelf's $want_relocations"; status=1; }
[ "$needed" = "$want_needed" ] || { echo "elf-aarch64: needed [$needed] against readelf's [$want_needed]"; status=1; }
if [ "$status" -ne 0 ]; then
  exit 1
fi
echo "elf-aarch64: every field equal to readelf's: machine aarch64, $segments program headers, $loads LOAD, $symbols symbols, $undefined undefined, $relocations relocations"
echo "elf-aarch64: it needs: $needed"

# The strict entry point, which every caller that maps or executes uses, must still refuse it by name.
set +e
./target/debug/examples/elfdump --strict "$DIR/libmain.so" > "$DIR/strict.txt" 2>&1
strict_status=$?
set -e
cat "$DIR/strict.txt"
if [ "$strict_status" -eq 0 ]; then
  echo "elf-aarch64: the strict x86_64-only entry point accepted an ARM64 file"
  exit 1
fi
if ! grep -q 'Machine(183)' "$DIR/strict.txt"; then
  echo "elf-aarch64: the strict entry point refused the file, but not by machine"
  exit 1
fi
echo "elf-aarch64: the strict x86_64-only entry point still refuses it by machine, Machine(183)"

# The helper's failure path, measured rather than asserted: a tool that is on PATH and cannot load its library
# must stop the row with a setup line, not let its silence become a verdict about the code (entry 273).
d=$(mktemp -d)
printf '#!/bin/sh\necho "llvm-nm: error while loading shared libraries: libLLVM-14.so.1: cannot open shared object file: No such file or directory" >&2\nexit 127\n' > "$d/llvm-nm"
chmod +x "$d/llvm-nm"
set +e
probe_out=$(PATH="$d:$PATH" bash -c '. scripts/llvm-tool.sh; llvm_tool llvm-nm' 2>&1)
probe_rc=$?
set -e
rm -rf "$d"
if [ "$probe_rc" != 1 ]; then
  echo "elf-aarch64: the helper accepted a tool that cannot load its library (exit $probe_rc)"
  exit 1
fi
case "$probe_out" in
  *"does not run, so nothing can be concluded"*) ;;
  *) echo "elf-aarch64: the helper did not say the tool could not be concluded from"; printf '%s\n' "$probe_out"; exit 1 ;;
esac
case "$probe_out" in
  *"apt install libllvm-14"*) ;;
  *) echo "elf-aarch64: the helper did not name the package to install"; printf '%s\n' "$probe_out"; exit 1 ;;
esac
printf '%s\n' "$probe_out"
echo "elf-aarch64: a tool that cannot load its library stops the row with a setup line, exit 1"
