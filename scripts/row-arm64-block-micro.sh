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
emitted() { sed -n "s/^block_micro: $1 nop(s), \([0-9]*\) bytes of emitted code.*/\1/p" "$work/micro.log" | head -1; }
one=$(per_run 1)
four=$(per_run 4)
one_bytes=$(emitted 1)
four_bytes=$(emitted 4)
mem_per_run=$(sed -n 's/^block_micro: 3 instruction(s) touching memory.* \([0-9]*\) ns per run, .*/\1/p' "$work/micro.log" | head -1)

for v in one four one_bytes four_bytes mem_per_run; do
  if [ -z "${!v:-}" ]; then fail "the measurement did not print $v, so the line below is not a measurement"; fi
done
if [ "$failures" -ne 0 ]; then echo "arm64 block micro: verdict - $failures check(s) failed"; exit 1; fi

# 1. The premise the subtraction rests on: a nop emits nothing. The one-nop and four-nop blocks emit the same bytes,
#    which are the prologue and the epilogue, so their per-run cost is what a block run costs before any guest
#    instruction. If a nop ever starts emitting code, the fixed cost stops being fixed and the incremental number below
#    is computed from a premise that no longer holds - which is why this is asserted rather than assumed.
if [ "$one_bytes" -ne "$four_bytes" ]; then
  fail "the one-nop block emits $one_bytes bytes and the four-nop block $four_bytes, so a nop emits code and the fixed cost is not fixed: the incremental cost below would be wrong"
fi
# 2. And the fixed cost does not grow with the number of instructions.
if [ "$one" -ne "$four" ] && { [ "$one" -gt $((four * 2)) ] || [ "$four" -gt $((one * 2)) ]; }; then
  fail "one nop costs $one ns per run and four nops cost $four ns per run, so what this row calls the fixed cost grows with the instruction count"
fi
# 3. The two numbers the entry quotes, both measured rather than averaged: the fixed cost of a run, and what one
#    memory-touching instruction adds to it. The second is the difference between the three-instruction block and the
#    one-nop block, divided by three, and there is deliberately no per-nop figure: a nop's marginal cost is not something
#    this data can measure, because the nop blocks emit no instructions at all (docs/DECISIONS.md entry 698).
incremental=$(( (mem_per_run - one) / 3 ))
if [ "$incremental" -le 0 ]; then
  fail "the block that loads, adds and stores costs $mem_per_run ns per run and the one-nop block $one, so the incremental cost per memory-touching instruction came out $incremental"
fi

# The host is printed beside the numbers, because a nanosecond figure without the machine it came from is a number
# presented as the code's cost: the runner and this builder host disagree by more than a factor of two on the same row
# (docs/DECISIONS.md entry 699).
host=$(uname -srm 2>/dev/null || echo unknown)
cpu=$(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo 2>/dev/null | head -1)
echo "arm64 block micro: host $host ${cpu:-unknown cpu}"
echo "arm64 block micro: fixed $one ns per block run, incremental $incremental ns per instruction that touches memory"
echo "arm64 block micro: the fixed cost is the one-nop block's own per-run cost (both nop blocks emit $one_bytes byte(s) and no instruction), and the incremental cost is ($mem_per_run - $one) / 3"
if [ "$failures" -ne 0 ]; then echo "arm64 block micro: verdict - $failures check(s) failed"; exit 1; fi
