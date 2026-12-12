#!/usr/bin/env bash
# Rung B6, second slice: a compiled `__thread` program, two threads, one shared image
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 181).
#
# Rung B6's acceptance line asks for "an oracle match on a program that uses `__thread`". This row is that
# program: our own C source, compiled by the same clang the other fixtures are assembled with, with the
# local-exec TLS model so the variables are reached through TPIDR_EL0. The object leaves the variable offsets
# as TPREL relocations, and scripts/arm64-tprel.py applies them the way a static linker does, printing every
# patch so the log shows which offsets the compiled code really used.
#
# Two threads run the same compiled function with different thread pointers, different stacks and different
# arguments, over one shared image, interleaved one instruction at a time. What makes the fixture able to fail:
# the function stores its argument into its own `__thread` variables and reads them back, and its volatile
# locals live on the stack, so a machine that shared one thread pointer or one stack between threads would
# report one block filled and the other empty, or a sum built from another thread's slots.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b6b" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6b
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b6b: no clang to compile the fixture with"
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
  echo "arm64 b6b: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b6b: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -O2 -ffreestanding -fno-pic -ftls-model=local-exec \
  -c fixtures/arm64/b6b/tls.c -o "$work/tls.o"
echo "arm64 b6b: fixture compiled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
python3 scripts/arm64-tprel.py "$work/tls.o" "$work/tls.text" "$work/syms.txt" | tee "$work/tprel.txt"
patches=$(grep -c 'tprel' "$work/tprel.txt")
echo "arm64 b6b: $patches TLS relocations applied, $(wc -c < "$work/tls.text") bytes of code"

# The three variables must sit at three different offsets, or the fixture could not tell one from another.
offsets=$(grep -o 'tprel 0x[0-9a-f]*' "$work/tprel.txt" | awk '{print $2}' | sort -u | tr '\n' ' ')
distinct=$(echo "$offsets" | wc -w)
echo "arm64 b6b: the compiled code reaches its variables at offsets:$offsets($distinct distinct)"
if [ "$distinct" -lt 3 ]; then
  echo "arm64 b6b: fewer than three distinct TLS offsets, so the program does not use three variables"
  exit 1
fi

python3 scripts/arm64-b6b-tls.py "$work/tls.text" 0x0 "$work/syms.txt" 2 > "$work/oracle.txt"
cargo run -q -p anyandroid-arm64 --example tlsprobe -- "$work/tls.text" 0x0 "$work/syms.txt" 2 > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6b: a thread trapped in the interpreter:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

threads=$(grep -c '^thread ' "$work/ours.txt")
echo "arm64 b6b: $threads threads ran the compiled function, each with its own thread pointer and stack"
if [ "$threads" -ne 2 ]; then
  echo "arm64 b6b: expected two threads, saw $threads"
  exit 1
fi

t0=$(awk '/^thread 0 /{print $4}' "$work/ours.txt")
t1=$(awk '/^thread 1 /{print $4}' "$work/ours.txt")
s0=$(awk '/^thread 0 /{print $6}' "$work/ours.txt")
s1=$(awk '/^thread 1 /{print $6}' "$work/ours.txt")
if [ "$t0" = "$t1" ] || [ "$s0" = "$s1" ]; then
  echo "arm64 b6b: the threads did not get separate thread pointers or stacks: $t0/$t1, $s0/$s1"
  exit 1
fi

# Each thread's own block must hold its own values: a shared thread pointer would leave the second block zero.
a0=$(awk '/^block 0 /{print $3}' "$work/ours.txt")
a1=$(awk '/^block 1 /{print $3}' "$work/ours.txt")
b0=$(awk '/^block 0 /{print $4}' "$work/ours.txt")
b1=$(awk '/^block 1 /{print $4}' "$work/ours.txt")
if [ "$a0" = "0000000000000000" ] || [ "$a1" = "0000000000000000" ] || [ "$a0" = "$a1" ]; then
  echo "arm64 b6b: the two threads did not keep their own variables: a $a0 and $a1, b $b0 and $b1"
  exit 1
fi
echo "arm64 b6b: thread 0 kept a=$a0 b=$b0, thread 1 kept a=$a1 b=$b1, in blocks at $t0 and $t1"

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6b: every thread's return value and both TLS blocks equal to the oracle's, bit for bit"
else
  echo "arm64 b6b: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
