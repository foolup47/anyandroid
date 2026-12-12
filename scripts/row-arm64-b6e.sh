#!/usr/bin/env bash
# Rung B6, fifth slice: the classic TLS general-dynamic pair and __tls_get_addr, written out
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 183).
#
# Entry 182 recorded that this clang emits a TLS descriptor for the global-dynamic model on aarch64 and rejects
# -mtls-dialect=trad, so the classic `adrp/add :tlsgd:` plus `bl __tls_get_addr` pair cannot be produced by the
# compiler here. This row exercises that pair anyway, from assembly we wrote, and says so: the fixture is the
# ABI's sequence, not compiler output.
#
# The resolver is the harness's: when the program counter reaches the address the call was relocated to, the
# harness reads the two-word index the guest built (module id, offset), checks the module, and answers with this
# thread's block plus the offset. No loader ran and there is no module table outside the harness.
#
# The expected results are written out in this row as arithmetic on the seed, not taken from either runner, so a
# wrong answer from both would still fail: the fixture stores the seed at the resolved address, reads it back,
# and adds one, and the variable must hold the seed at offset 0x18 of the thread's block.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b6e" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6e
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b6e: no clang to assemble the fixture with"
  exit 1
fi

mkdir -p "$work/wheel"
if [ ! -d "$work/py/unicorn" ]; then
  python3 -m pip download --quiet --disable-pip-version-check --no-deps --dest "$work/wheel" unicorn==2.0.1.post1
  python3 -m pip install --quiet --disable-pip-version-check --no-index --find-links "$work/wheel" \
    --target "$work/py" unicorn==2.0.1.post1
fi
export PYTHONPATH="$work/py:${PYTHONPATH:-}"

wheel=$(ls "$work"/wheel/unicorn-*.whl 2>/dev/null | head -1)
if [ -n "$wheel" ]; then
  echo "arm64 b6e: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b6e: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b6e/tlsgd.s -o "$work/tlsgd.o"
echo "arm64 b6e: fixture assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*'), $(wc -c < "$work/tlsgd.o") bytes of object"
python3 scripts/arm64-tlsgd.py "$work/tlsgd.o" 0x3000 "$work/tlsgd.text" "$work/syms.txt" | tee "$work/relocs.txt"
calls=$(grep -c 'call to resolver' "$work/relocs.txt")
echo "arm64 b6e: $calls call to __tls_get_addr relocated, $(wc -c < "$work/tlsgd.text") bytes of code"
if [ "$calls" -ne 1 ]; then
  echo "arm64 b6e: expected one call to the resolver, saw $calls"
  exit 1
fi

status=0
for seed in 7 11 100; do
  python3 scripts/arm64-b6e-tlsgd.py "$work/tlsgd.text" 0x0 "$work/syms.txt" "$seed" >> "$work/oracle.txt"
  cargo run -q -p anyandroid-arm64 --example tlsgd -- "$work/tlsgd.text" 0x0 "$work/syms.txt" "$seed" >> "$work/ours.txt"
  want_ret=$(printf '%016x' $((seed + 1)))
  want_var=$(printf '%016x' "$seed")
  line=$(grep "^probe seed $seed " "$work/ours.txt")
  case "$line" in
    *"offset 0x18"*) ;;
    *) echo "arm64 b6e: seed $seed resolved an offset other than 0x18: $line"; status=1 ;;
  esac
  case "$line" in
    *"ret $want_ret"*) ;;
    *) echo "arm64 b6e: seed $seed returned something other than $want_ret: $line"; status=1 ;;
  esac
  case "$line" in
    *"var $want_var"*) ;;
    *) echo "arm64 b6e: seed $seed left something other than $want_var in its variable: $line"; status=1 ;;
  esac
  echo "arm64 b6e: seed $seed returned $want_ret and left $want_var, which is the seed plus one and the seed"
done
if [ "$status" -ne 0 ]; then
  exit 1
fi

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6e: the interpreter trapped:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6e: every seed's return value, offset and variable equal to the oracle's, bit for bit"
else
  echo "arm64 b6e: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
