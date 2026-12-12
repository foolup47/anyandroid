#!/usr/bin/env bash
# Rung B6, first slice: the thread pointer, and two guest threads over one memory image
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 180).
#
# Rung B6's row asks for threads, TLS placement, TPIDR_EL0, the stack, varargs and __tls_get_addr. This row
# covers the first three of those and nothing else. One body runs as two threads: each thread is a machine
# with its own registers and its own TPIDR_EL0, and all of them read and write one shared memory image. The
# harness interleaves the threads one instruction at a time; the oracle emulates one thread per Unicorn
# instance, so it runs them in turn over an image it carries from one to the next.
#
# What makes the fixture able to fail: the body writes its argument at TPIDR_EL0 and reads it back, and it
# reads a word the harness seeded at TPIDR_EL0+0x10 for that thread alone. A body that ignored the thread
# pointer, or an interpreter that shared one thread pointer between machines, would put both threads in the
# same block and report the same seeded word twice.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b6a" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b6a: no clang to assemble the fixture with"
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
  echo "arm64 b6a: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b6a: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b6a/cases.s -o "$work/cases.o"
python3 scripts/arm64-obj.py "$work/cases.o" "$work/cases.text" "$work/syms.txt"
echo "arm64 b6a: fixture $(wc -c < "$work/cases.text") bytes of .text, assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"

python3 scripts/arm64-b6-threads.py "$work/cases.text" 0x0 "$work/syms.txt" 2 > "$work/oracle.txt"
cargo run -q -p anyandroid-arm64 --example threads -- "$work/cases.text" 0x0 "$work/syms.txt" 2 > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6a: a thread trapped in the interpreter:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

# The count below is what catches an empty run, but only through grep's exit status inside an assignment under
# set -e, which a later edit could remove without anyone noticing. The row states the check instead
# (docs/DECISIONS.md entry 249).
if [ ! -s "$work/ours.txt" ]; then
  echo "arm64 b6a: the interpreter produced no result lines, so the two threads were never compared"
  exit 1
fi
threads=$(grep -c '^thread ' "$work/ours.txt")
echo "arm64 b6a: $threads threads ran, each with its own thread pointer and its own registers"
if [ "$threads" -ne 2 ]; then
  echo "arm64 b6a: expected two threads, saw $threads"
  exit 1
fi

# The two threads must not share a block, and must not report the same seeded word.
t0=$(awk '/^thread 0 /{print $4}' "$work/ours.txt")
t1=$(awk '/^thread 1 /{print $4}' "$work/ours.txt")
s0=$(awk '/^thread 0 /{print $10}' "$work/ours.txt")
s1=$(awk '/^thread 1 /{print $10}' "$work/ours.txt")
if [ "$t0" = "$t1" ] || [ "$s0" = "$s1" ]; then
  echo "arm64 b6a: the threads did not get separate blocks: tpidr $t0 and $t1, seeded $s0 and $s1"
  exit 1
fi
echo "arm64 b6a: thread 0 at $t0 read back seeded $s0, thread 1 at $t1 read back seeded $s1"

# The region dump is the shared image: it must hold both threads' values, which is what makes it shared.
region=$(grep '^region ' "$work/ours.txt")
w0=$(echo "$region" | awk '{print $3}')
w5=$(echo "$region" | awk '{print $8}')
if [ "$w0" = "$w5" ]; then
  echo "arm64 b6a: the shared image holds one value where two threads wrote: $w0 at both offsets"
  exit 1
fi
echo "arm64 b6a: the shared image holds $w0 at offset 0 and $w5 at offset 40, one per thread"

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6a: every thread's registers and the shared region equal to the oracle's, bit for bit"
else
  echo "arm64 b6a: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
