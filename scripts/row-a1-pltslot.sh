#!/usr/bin/env bash
# Where does a PLT slot whose symbol nothing provides fail: at load, or at the first call (entry 320).
#
# The fixture imports one function through the PLT and defines nothing by that name. The probe loads it twice through
# the real `map::load`: with a resolver that answers nothing, and with one that answers. The first line is the
# measurement - our loader binds eagerly, so the failure lands at load - and the second shows the PLT slot holding the
# resolver's address, by calling the guest's own function through it.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "a1 pltslot" "builds an ELF fixture with the host cc and loads it in this process"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

work=target/a1-pltslot
mkdir -p "$work"
src=crates/loader/fixture/pltslot.c
so=$work/libpltslot.so
set +e
bash scripts/elf-cc.sh "$so" "$src" -shared -fPIC -nostdlib -O2 -Wl,--hash-style=sysv -Wl,--build-id=none > "$work/elf-cc.log" 2>&1
rc=$?
set -e
if [ "$rc" = 3 ]; then
  echo "a1 pltslot: skipped, no C compiler on this host can produce an ELF"
  cat "$work/elf-cc.log"
  exit 0
fi
[ "$rc" = 0 ] || { echo "a1 pltslot: the fixture was not built; the compiler's own error is above"; cat "$work/elf-cc.log"; exit 1; }

out=$(mktemp); trap 'rm -f "$out"' EXIT
cargo run -q -p anyandroid-loader --example pltslot -- "$so" > "$out" 2>&1 || {
  echo "a1 pltslot: the probe failed:"; cat "$out"; exit 1; }
cat "$out"

# The census is what says the fixture really carries a PLT relocation and not a plain undefined symbol.
python3 scripts/relocation-census.py "$so" | sed -n 's/^relocation-census:   \(R_X86_64_JUMP_SLOT .*\)$/a1 pltslot: the fixture carries \1/p'

grep -qxF 'pltslot: with nothing providing the symbol, the load failed: the object imports a1_absent and it was not resolved' "$out" || {
  echo "a1 pltslot: the failure did not land at load, or it did not name the symbol"; exit 1; }
grep -qxF 'pltslot: with a resolver that answers, the load succeeded and the call returned 43' "$out" || {
  echo "a1 pltslot: the PLT slot did not carry the resolver's address"; exit 1; }
grep -q 'R_X86_64_JUMP_SLOT 1 in .rela.plt' <(python3 scripts/relocation-census.py "$so") || {
  echo "a1 pltslot: the fixture carries no JUMP_SLOT, so nothing about a PLT slot was measured"; exit 1; }
echo "a1 pltslot: a symbol nothing provides fails at load, not at the first call, and with a resolver the PLT slot is the resolver's address"
