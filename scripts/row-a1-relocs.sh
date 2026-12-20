#!/usr/bin/env bash
# What the loader writes for R_X86_64_64 and JUMP_SLOT, measured against the image (entry 322).
#
# The fixture carries two R_X86_64_64 slots, whose addends differ by four ints, and one JUMP_SLOT. The probe loads it
# once with a resolver that names a real array and a real function, reads both slots back out of the mapped image, and
# checks the pointer arithmetic: the addend-0 slot is the resolver's address, the addend-16 slot is that address plus
# sixteen and dereferences to the array's fifth element, and the call through the PLT returns what the resolver's
# function returns. The row fails if the fixture carries either kind zero times, because then nothing was measured.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "a1 relocs" "builds an ELF fixture with the host cc and loads it in this process"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

work=target/a1-relocs
mkdir -p "$work"
src=crates/loader/fixture/relocs.c
so=$work/librelocs.so
set +e
bash scripts/elf-cc.sh "$so" "$src" -shared -fPIC -nostdlib -O2 -Wl,--hash-style=sysv -Wl,--build-id=none > "$work/elf-cc.log" 2>&1
rc=$?
set -e
if [ "$rc" = 3 ]; then
  echo "a1 relocs: skipped, no C compiler on this host can produce an ELF"
  cat "$work/elf-cc.log"
  exit 0
fi
[ "$rc" = 0 ] || { echo "a1 relocs: the fixture was not built; the compiler's own error is above"; cat "$work/elf-cc.log"; exit 1; }

out=$(mktemp); trap 'rm -f "$out"' EXIT
cargo run -q -p anyandroid-loader --example relocs -- "$so" > "$out" 2>&1 || {
  echo "a1 relocs: the probe failed:"; cat "$out"; exit 1; }
cat "$out"

# The census is what says the fixture really carries both kinds: a fixture that emitted only RELATIVE relocations would
# let every assertion below pass while measuring nothing.
census=$(python3 scripts/relocation-census.py "$so")
echo "$census" | sed -n 's/^relocation-census:   \(R_X86_64_64 .*\)$/a1 relocs: the fixture carries \1/p'
echo "$census" | sed -n 's/^relocation-census:   \(R_X86_64_JUMP_SLOT .*\)$/a1 relocs: the fixture carries \1/p'

for line in \
  "relocs: R_X86_64_64 with addend 0 holds the resolver's address" \
  "relocs: R_X86_64_64 with addend 16 holds the resolver's address plus 16" \
  "relocs: the addend-16 slot reads 5, the fifth element of the array the resolver named" \
  "relocs: the JUMP_SLOT call returned 43"
do
  grep -qxF "$line" "$out" || { echo "a1 relocs: the probe did not say: $line"; exit 1; }
done

grep -q 'R_X86_64_64 2 in .rela.dyn' <<< "$census" || {
  echo "a1 relocs: the fixture does not carry two R_X86_64_64 relocations, so the addend was not measured"; exit 1; }
grep -q 'R_X86_64_JUMP_SLOT 1 in .rela.plt' <<< "$census" || {
  echo "a1 relocs: the fixture carries no JUMP_SLOT, so nothing about a PLT slot was measured"; exit 1; }
echo "a1 relocs: R_X86_64_64 is the symbol plus its addend and JUMP_SLOT is the symbol, both read back out of the image"
