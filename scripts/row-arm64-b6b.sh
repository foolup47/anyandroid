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
#
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 607). The bytes are the relocated text: this object leaves its TLS offsets as TPREL relocations, so the script that applies
# them the way a static linker does is named here as the extractor, and the provenance assertion compares what that script
# produces - the same program the committed bytes and the golden came from - rather than the object's unrelocated section.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6b
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b6b/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b6b: $pins_line"
  exit 1
fi
echo "arm64 b6b: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_CC_ARGS=(-O2 -ffreestanding -fno-pic -ftls-model=local-exec)
  FIXTURE_OBJ_SCRIPT=scripts/arm64-tprel.py
  FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6b-tls.py
  FIXTURE_ORACLE_RUNS=(2)
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b6b/tls.c); then
    echo "arm64 b6b: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b6b: /'
  # The three variables must sit at three different offsets, or the fixture could not tell one from another. Those offsets are
  # read out of an object a compiler produced, so they are printed only where this host's compiler is the one the committed
  # bytes came from; the claim that runs on every host is taken from the committed golden instead, and says the same thing
  # about the fixture without encoding any compiler's choice as an expectation (docs/DECISIONS.md entry 609).
  if [ -s "$work/extract.txt" ]; then
    offsets=$(grep -o 'tprel 0x[0-9a-f]*' "$work/extract.txt" | awk '{print $2}' | sort -u | tr '\n' ' ')
    distinct=$(echo "$offsets" | wc -w)
    echo "arm64 b6b: the compiled code reaches its variables at offsets:$offsets($distinct distinct)"
    if [ "$distinct" -lt 3 ]; then
      echo "arm64 b6b: fewer than three distinct TLS offsets, so the program does not use three variables"
      exit 1
    fi
  else
    echo "arm64 b6b: the compiled code's TLS offsets: NOT RUN, they are read from an object this host's compiler did not produce"
  fi
else
  echo "arm64 b6b: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 compiler"
  echo "arm64 b6b: live oracle against the committed golden: NOT RUN, this host has no AArch64 compiler and no oracle"
  echo "arm64 b6b: the compiled code's TLS offsets: NOT RUN, they are in the object the compiler produced"
fi

cargo run -q -p anyandroid-arm64 --example tlsprobe -- "$work/cases.text" 0x0 "$work/syms.txt" 2 > "$work/ours.txt"
if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6b: a thread trapped in the interpreter:"
  grep TRAP "$work/ours.txt"
  exit 1
fi
if [ ! -s "$work/ours.txt" ]; then
  echo "arm64 b6b: the interpreter produced no result lines, so the two threads were never compared"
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

# The golden itself must show three values written at three places in a thread's block, or the fixture would not be the
# program this row claims; the interpreter's own blocks are then required to match the golden word for word by the diff below.
for t in 0 1; do
  written=$(awk -v t="$t" '$1=="block" && $2==t {for (i=3; i<=NF; i++) if ($i != "0000000000000000") n++} END {print n+0}' "$work/oracle.txt")
  if [ "$written" -ne 3 ]; then
    echo "arm64 b6b: the committed golden shows $written value(s) in thread $t's block where the program writes three"
    exit 1
  fi
done
echo "arm64 b6b: the committed golden shows three values at three places in each thread's block, and the interpreter's blocks are compared to it word for word"

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6b: assertions - interpreter against the committed golden: RAN and agreed, every thread's return value and both TLS blocks"
else
  echo "arm64 b6b: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
