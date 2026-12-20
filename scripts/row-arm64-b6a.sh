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
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 606). The helper carries the pins, the staging and the provenance assertions, and prints each only after it has run.
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b6a/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b6a: $pins_line"
  exit 1
fi
echo "arm64 b6a: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_CC_ARGS=()
  FIXTURE_ORACLE_ARGS=()
  FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6-threads.py
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b6a/cases.s); then
    echo "arm64 b6a: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b6a: /'
else
  echo "arm64 b6a: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b6a: live oracle against the committed golden: NOT RUN, this host has no AArch64 assembler and no oracle"
fi

cargo run -q -p anyandroid-arm64 --example threads -- "$work/cases.text" 0x0 "$work/syms.txt" 2 > "$work/ours.txt"
if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6a: a thread trapped in the interpreter:"
  grep TRAP "$work/ours.txt"
  exit 1
fi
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

region=$(grep '^region ' "$work/ours.txt")
w0=$(echo "$region" | awk '{print $3}')
w5=$(echo "$region" | awk '{print $8}')
if [ "$w0" = "$w5" ]; then
  echo "arm64 b6a: the shared image holds one value where two threads wrote: $w0 at both offsets"
  exit 1
fi
echo "arm64 b6a: the shared image holds $w0 at offset 0 and $w5 at offset 40, one per thread"

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6a: assertions - interpreter against the committed golden: RAN and agreed, every thread and the region"
else
  echo "arm64 b6a: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
