#!/usr/bin/env bash
# What one block run costs, split into the fixed cost and the cost of a guest instruction (docs/DECISIONS.md entry 697).
#
# Why this row exists: the P0 bench says a block run costs about 500 nanoseconds for 2.86 guest instructions, and the
# interpreter charges 16.5 nanoseconds for an instruction. A number that large has to be split before anything is changed,
# or the next cut optimises whatever the last person guessed. `examples/block_micro.rs` runs one block in a loop, so the
# fixed cost - the call, the copy into the executable page, the prologue and the epilogue - is measured on a block of
# `nop` words with no guest work in it, and then on a block whose three instructions load, add and store through the
# context, which is what P0's instruction stream is mostly made of.
#
# What the row asserts is that the measurement discriminates: the fixed cost is the same for one nop and four nops, the
# per-instruction cost of the memory block is larger than the nop block's, and every line the entry quotes is printed here.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=target/arm64-block-micro
mkdir -p "$work"
failures=0
fail() { echo "arm64 block micro: FAILED: $1"; failures=$((failures + 1)); }

cargo build -q --release -p anyandroid-arm64 --example block_micro
./target/release/examples/block_micro 300000 > "$work/micro.log" 2>&1 || {
  cat "$work/micro.log"; echo "arm64 block micro: verdict - the measurement did not run"; exit 1; }
cat "$work/micro.log"

per_run() { sed -n "s/^block_micro: $1 nop(s).* \([0-9]*\) ns per run, .*/\1/p" "$work/micro.log" | head -1; }
one=$(per_run 1)
four=$(per_run 4)
mem_per_instruction=$(sed -n 's/^block_micro: 3 instruction(s) touching memory.* \([0-9]*\) ns per instruction$/\1/p' "$work/micro.log" | head -1)
nop_per_instruction=$(sed -n 's/^block_micro: 4 nop(s).* \([0-9]*\) ns per instruction$/\1/p' "$work/micro.log" | head -1)

for v in one four mem_per_instruction nop_per_instruction; do
  if [ -z "${!v:-}" ]; then fail "the measurement did not print $v, so the line below is not a measurement"; fi
done
if [ "$failures" -ne 0 ]; then echo "arm64 block micro: verdict - $failures check(s) failed"; exit 1; fi

# 1. The fixed cost does not grow with the number of instructions: one nop and four nops cost the same run. If this ever
#    reds, the "fixed cost" the entry quotes is not fixed and the split below is measuring something else.
if [ "$one" -ne "$four" ] && { [ "$one" -gt $((four * 2)) ] || [ "$four" -gt $((one * 2)) ]; }; then
  fail "one nop costs $one ns per run and four nops cost $four ns per run, so what the entry calls the fixed cost grows with the instruction count"
fi
# 2. The memory block's per-instruction cost is larger than a nop's, which is what makes it the interesting one: a nop does
#    nothing and the memory block loads, adds and stores through the context.
if [ "$mem_per_instruction" -le "$nop_per_instruction" ]; then
  fail "the block that loads, adds and stores costs $mem_per_instruction ns per instruction and the nop block $nop_per_instruction, so the memory traffic the entry blames is not visible"
fi

echo "arm64 block micro: fixed $one ns per block run, $nop_per_instruction ns per nop instruction, $mem_per_instruction ns per instruction that touches memory"
echo "arm64 block micro: a block run costs the same for one nop and four, and a guest instruction that touches memory costs more than one that does not, which is the split the entry quotes"
if [ "$failures" -ne 0 ]; then echo "arm64 block micro: verdict - $failures check(s) failed"; exit 1; fi
