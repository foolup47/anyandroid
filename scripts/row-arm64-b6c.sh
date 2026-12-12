#!/usr/bin/env bash
# Rung B6, third slice: two compiled modules' global-dynamic TLS, through a descriptor, per thread
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 182).
#
# This clang, for this target, does not emit `__tls_get_addr` for `-ftls-model=global-dynamic`: it emits a TLS
# descriptor, `adrp`/`ldr`/`add`/`blr` through a 16-byte descriptor whose first word is a resolver and whose
# second word is the module id. `-mtls-dialect=trad` is rejected by this clang for aarch64, so the classic
# `__tls_get_addr` pair cannot be produced here and stays a separate open check.
#
# The resolver is the harness's, not a dynamic linker's: when a task's program counter reaches a module's
# resolver address, the harness reads the descriptor the guest passed in x0, takes the module id from the
# descriptor's second word, and answers with the offset from this thread's thread pointer to that module's block
# for this thread. Each module has its own resolver address, so no single piece of resolver code answers for
# both modules, and the module id the answer depends on comes from the descriptor the compiled code built.
#
# What makes the fixture able to fail: two modules write different values at different offsets from their own
# thread pointer, and each task runs on its own stack. A resolver that answered for the wrong module would put
# both modules' values in one block; one that answered for the wrong thread would put two threads' values in one
# block; and a stack shared between two tasks of one thread would return one task to the other's stop address.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b6c" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6c
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b6c: no clang to compile the fixture with"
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
  echo "arm64 b6c: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b6c: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

echo "arm64 b6c: fixtures compiled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
for m in a b; do
  "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -O2 -ffreestanding -fPIC -ftls-model=global-dynamic \
    -c "fixtures/arm64/b6c/mod_$m.c" -o "$work/mod_$m.o"
done
python3 scripts/arm64-tlsdesc.py "$work/mod_a.o" 1 0x0000 0x2000 0x3000 "$work/a.text" "$work/a.syms" | tee "$work/tlsdesc.txt"
python3 scripts/arm64-tlsdesc.py "$work/mod_b.o" 2 0x1000 0x2020 0x3008 "$work/b.text" "$work/b.syms" | tee -a "$work/tlsdesc.txt"
patches=$(grep -c 'kind 0x23[234]' "$work/tlsdesc.txt")
echo "arm64 b6c: $patches descriptor relocations applied across 2 modules, $(wc -c < "$work/a.text") and $(wc -c < "$work/b.text") bytes of code"
if [ "$patches" -ne 6 ]; then
  echo "arm64 b6c: expected three patched relocations per module, saw $patches"
  exit 1
fi

python3 scripts/arm64-b6c-tlsdesc.py "$work/a.text" "$work/a.syms" "$work/b.text" "$work/b.syms" 2 > "$work/oracle.txt"
cargo run -q -p anyandroid-arm64 --example tlsdesc -- "$work/a.text" "$work/a.syms" "$work/b.text" "$work/b.syms" 2 > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6c: a task trapped in the interpreter:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

served=$(awk '/^threads /{print $6}' "$work/ours.txt")
echo "arm64 b6c: 2 threads x 2 modules ran, and the resolver answered $served times"
if [ "$served" -ne 4 ]; then
  echo "arm64 b6c: expected four resolver answers, saw $served"
  exit 1
fi

# Per module: the two modules' blocks must hold different values. Per thread: the two threads' blocks must too.
for t in 0 1; do
  a=$(awk -v t="$t" '$1=="block" && $2==t && $3==1 {print $4}' "$work/ours.txt")
  b=$(awk -v t="$t" '$1=="block" && $2==t && $3==2 {print $4}' "$work/ours.txt")
  if [ "$a" = "$b" ] || [ "$a" = "0000000000000000" ] || [ "$b" = "0000000000000000" ]; then
    echo "arm64 b6c: thread $t did not keep its two modules apart: module 1 $a, module 2 $b"
    exit 1
  fi
  echo "arm64 b6c: thread $t kept module 1's value $a and module 2's value $b in separate blocks"
done
for m in 1 2; do
  a=$(awk -v m="$m" '$1=="block" && $2==0 && $3==m {print $4}' "$work/ours.txt")
  b=$(awk -v m="$m" '$1=="block" && $2==1 && $3==m {print $4}' "$work/ours.txt")
  if [ "$a" = "$b" ]; then
    echo "arm64 b6c: the two threads shared module $m's block: $a at both"
    exit 1
  fi
  echo "arm64 b6c: module $m kept thread 0's value $a apart from thread 1's $b"
done

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6c: every task's return value and every block equal to the oracle's, bit for bit"
else
  echo "arm64 b6c: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
