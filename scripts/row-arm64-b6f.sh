#!/usr/bin/env bash
# Rung B6, sixth slice: a compiled variadic call, and the regression for the defect it found
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 184).
#
# Part one is the ABI check: a compiled function calls sumv(10, seed+1 .. seed+10). Eight arguments travel in
# x0..x7 and two on the stack, and the callee spills the register arguments into its register save area, so both
# halves of the calling convention have to be right for the sum to come out. The expected sum is 10*seed+55,
# written out in this row as arithmetic on the seed rather than taken from either runner.
#
# Part two is the regression for what part one found: `cmp x0, #1` is a SUBS whose destination is register 31,
# and with S set that is the zero register, not the stack pointer. The interpreter wrote the subtraction's
# result into sp, so the register save area landed at 0x30.. and zeroed the code the run was about to fetch. The
# regression keeps sp in a general register, runs the flags forms, and returns the difference, which must be 0.
#
# Both fixtures are compiled or assembled here and their code relocations applied by scripts/arm64-reloc.py: an
# unapplied `bl` is a branch to itself, which is a loop rather than an answer.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b6f" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6f
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b6f: no clang to compile the fixture with"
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
  echo "arm64 b6f: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b6f: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

echo "arm64 b6f: fixtures built by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -O2 -ffreestanding -fno-pic -c fixtures/arm64/b6f/varargs.c -o "$work/varargs.o"
python3 scripts/arm64-reloc.py "$work/varargs.o" "$work/varargs.text" "$work/varargs.syms" | tee "$work/varargs.relocs.txt"
"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b6f/cmp_sp.s -o "$work/cmp.o"
python3 scripts/arm64-reloc.py "$work/cmp.o" "$work/cmp.text" "$work/cmp.syms" | tee "$work/cmp.relocs.txt"
calls=$(grep -c 'kind 0x11b' "$work/varargs.relocs.txt" || true)
echo "arm64 b6f: the variadic fixture needed $calls call relocated, $(wc -c < "$work/varargs.text") bytes of code"
if [ "$calls" -lt 1 ]; then
  echo "arm64 b6f: the variadic fixture has no call to relocate, so it does not call sumv"
  exit 1
fi

status=0
for seed in 7 11 100; do
  python3 scripts/arm64-b6f-varargs.py "$work/varargs.text" 0x0 "$work/varargs.syms" "$seed" >> "$work/varargs.oracle.txt"
  cargo run -q -p anyandroid-arm64 --example aapcs -- "$work/varargs.text" 0x0 "$work/varargs.syms" "$seed" >> "$work/varargs.ours.txt"
  want=$(printf '%016x' $((10 * seed + 55)))
  line=$(grep "^probe seed $seed " "$work/varargs.ours.txt" || true)
  case "$line" in
    *"ret $want"*) echo "arm64 b6f: ten variadic arguments summed to $want, which is ten times the seed plus 55" ;;
    *) echo "arm64 b6f: seed $seed summed to something other than $want: $line"; status=1 ;;
  esac
done
for seed in 0 1 7; do
  python3 scripts/arm64-b6f-varargs.py "$work/cmp.text" 0x0 "$work/cmp.syms" "$seed" >> "$work/cmp.oracle.txt"
  cargo run -q -p anyandroid-arm64 --example aapcs -- "$work/cmp.text" 0x0 "$work/cmp.syms" "$seed" >> "$work/cmp.ours.txt"
  line=$(grep "^probe seed $seed " "$work/cmp.ours.txt" || true)
  case "$line" in
    *"ret 0000000000000000"*) echo "arm64 b6f: with seed $seed the stack pointer came back unchanged after cmp and cmn" ;;
    *) echo "arm64 b6f: seed $seed changed the stack pointer: $line"; status=1 ;;
  esac
done
if [ "$status" -ne 0 ]; then
  exit 1
fi

if grep -q TRAP "$work/varargs.ours.txt" "$work/cmp.ours.txt"; then
  echo "arm64 b6f: the interpreter trapped:"
  grep TRAP "$work/varargs.ours.txt" "$work/cmp.ours.txt"
  exit 1
fi

for pair in "varargs" "cmp"; do
  if diff -u "$work/$pair.oracle.txt" "$work/$pair.ours.txt" > "$work/$pair.diff.txt"; then
    echo "arm64 b6f: $pair equal to the oracle's, bit for bit"
  else
    echo "arm64 b6f: the interpreter and the oracle disagree on $pair:"
    head -20 "$work/$pair.diff.txt"
    exit 1
  fi
done
