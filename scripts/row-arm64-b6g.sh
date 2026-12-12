#!/usr/bin/env bash
# Rung B6, seventh slice: a call that crosses a thunk (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 185).
#
# `probe` calls an address that is not guest code. The harness services that call the way a host boundary would:
# it keeps the guest's return address, calls back into guest code with an argument of its own, waits for that
# nested call to come back, and lets the guest continue after its call. So one call crosses the boundary twice,
# and the answer travels back through both.
#
# The expected result is written out here as arithmetic on the seed: the boundary answers with 100, the guest
# callee adds one, and `probe` adds the seed it kept in a callee-saved register, so the return value is
# seed + 101. A resume at the wrong address, or a nested call that never came back, changes the value or never
# reaches the stop point.
#
# What this does not do: no host code runs. The boundary is an address the harness watches for, and the "host"
# side is this program's own bookkeeping. It is the shape of a thunk, not a real one.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b6g" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6g
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b6g: no clang to assemble the fixture with"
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
  echo "arm64 b6g: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b6g: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b6g/thunk.s -o "$work/thunk.o"
echo "arm64 b6g: fixture assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
python3 scripts/arm64-reloc.py "$work/thunk.o" "$work/thunk.text" "$work/syms.txt" | tee "$work/relocs.txt"
echo "arm64 b6g: $(wc -c < "$work/thunk.text") bytes of code"

status=0
for seed in 0 7 100; do
  python3 scripts/arm64-b6g-thunk.py "$work/thunk.text" 0x0 "$work/syms.txt" "$seed" >> "$work/oracle.txt"
  cargo run -q -p anyandroid-arm64 --example thunk -- "$work/thunk.text" 0x0 "$work/syms.txt" "$seed" >> "$work/ours.txt"
  want=$(printf '%016x' $((seed + 101)))
  line=$(grep "^probe seed $seed " "$work/ours.txt" || true)
  case "$line" in
    *"crossed 1 ret $want"*) echo "arm64 b6g: seed $seed crossed the boundary once and returned $want, which is the seed plus 101" ;;
    *) echo "arm64 b6g: seed $seed did not return $want across one crossing: $line"; status=1 ;;
  esac
done
if [ "$status" -ne 0 ]; then
  exit 1
fi

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6g: the interpreter trapped:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6g: every seed's return value and crossing count equal to the oracle's, bit for bit"
else
  echo "arm64 b6g: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
