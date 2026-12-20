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
#
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 610). Both modules are compiled, so the fixture also records the compiler their bytes came from: where this host's compiler
# is not that one, the two byte comparisons are named NOT RUN with both identities and the oracle half still runs over the
# committed bytes. The two texts are staged as a pair, and the oracle takes both of them and no load address, which is why the
# helper lets a rung name the oracle's own arguments.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6c
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b6c/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b6c: $pins_line"
  exit 1
fi
echo "arm64 b6c: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_CC_ARGS=(-O2 -ffreestanding -fPIC -ftls-model=global-dynamic)
  FIXTURE_OBJ_SCRIPT=scripts/arm64-tlsdesc.py
  FIXTURE_OBJ_ARGS=(1 0x0000 0x2000 0x3000)
  FIXTURE_SECOND_SOURCE=fixtures/arm64/b6c/mod_b.c
  FIXTURE_SECOND_OBJ_ARGS=(2 0x1000 0x2020 0x3008)
  FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6c-tlsdesc.py
  FIXTURE_ORACLE_CALL=("$work/cases.text" "$work/syms.txt" "$work/cases2.text" "$work/syms2.txt")
  FIXTURE_ORACLE_RUNS=(2)
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b6c/mod_a.c); then
    echo "arm64 b6c: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b6c: /'
  # Three patched relocations per module, read out of the objects this host compiled; where it compiled none, the claim that
  # runs everywhere is the one below, taken from the committed golden.
  if [ -s "$work/extract.txt" ]; then
    cat "$work/extract.txt" "$work/extract2.txt" > "$work/tlsdesc.txt"
    patches=$(grep -c 'kind 0x23[234]' "$work/tlsdesc.txt")
    echo "arm64 b6c: $patches descriptor relocations applied across 2 modules, $(wc -c < "$work/cases.text") and $(wc -c < "$work/cases2.text") bytes of code"
    if [ "$patches" -ne 6 ]; then
      echo "arm64 b6c: expected three patched relocations per module, saw $patches"
      exit 1
    fi
  else
    echo "arm64 b6c: the descriptor relocations: NOT RUN, they are read from objects this host's compiler did not produce"
  fi
else
  echo "arm64 b6c: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 compiler"
  echo "arm64 b6c: the second module's .text against the committed bytes: NOT RUN, this host has no AArch64 compiler"
  echo "arm64 b6c: live oracle against the committed golden: NOT RUN, this host has no AArch64 compiler and no oracle"
  echo "arm64 b6c: the descriptor relocations: NOT RUN, they are read from objects this host's compiler did not produce"
fi

cargo run -q -p anyandroid-arm64 --example tlsdesc -- "$work/cases.text" "$work/syms.txt" "$work/cases2.text" "$work/syms2.txt" 2 > "$work/ours.txt"
if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6c: a task trapped in the interpreter:"
  grep TRAP "$work/ours.txt"
  exit 1
fi
if [ ! -s "$work/ours.txt" ]; then
  echo "arm64 b6c: the interpreter produced no result lines, so no task was compared"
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
  echo "arm64 b6c: assertions - interpreter against the committed golden: RAN and agreed, every task's return value and every block"
else
  echo "arm64 b6c: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
