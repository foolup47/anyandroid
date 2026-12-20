#!/usr/bin/env bash
# Two threads over one shared image, contending for an address with the exclusive pair (docs/DECISIONS.md
# entry 237). The schedule is the harness's round robin, one instruction at a time, so the interleaving is fixed
# and written down; nothing here runs concurrently and no claim is made about memory ordering.
#
# The three runs answer different questions:
#   same      two threads, one address: one store-exclusive fails and the counter is 1, which is the shared
#             reservation doing its work
#   crossthread  thread 0 claims, thread 1 stores, thread 0's store-exclusive must fail
#   disjoint  two threads, addresses eight bytes apart: each counter is 1 and both stores succeed
#   self      one thread that clears its own monitor with a plain store: the store-exclusive fails, status 1
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b2contend" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"

cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b2contend

mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
[ -n "$cc" ] || { echo "arm64 b2contend: no clang to assemble the fixture with"; exit 1; }

cargo build -q -p anyandroid-arm64 --example threads

run() {
  local name=$1 count=$2
  "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c "fixtures/arm64/b2contend/$name.s" -o "$work/$name.o"
  python3 scripts/arm64-obj.py "$work/$name.o" "$work/$name.text" "$work/$name.syms"
  local out
  out=$(./target/debug/examples/threads "$work/$name.text" 0x0 "$work/$name.syms" "$count")
  printf '%s\n' "$out" > "$work/last-$name.out"
  echo "arm64 b2contend $name: $(echo "$out" | tail -1 | cut -d' ' -f1-2)"
  echo "$out" | grep -E '^thread ' | sed "s/^/arm64 b2contend $name: /"
  echo "$out" | tail -1 | sed "s/^/arm64 b2contend $name: /"
  echo "$out"
}

# same: both threads' loads precede both stores, so both stores find their own monitors and both succeed. This is
# a CHARACTERIZATION of the model, not a pass criterion: a model with a shared reservation would fail the second
# store-exclusive with status 1 and the guest would retry. The row prints what happens and does not assert it as
# correct (docs/DECISIONS.md entries 237 and 238).
out=$(run same 2)
grep -q "^thread " "$work/last-same.out" || { echo "arm64 b2contend: same: the run did not finish"; exit 1; }
case "$(cat "$work/last-same.out")" in
  *TRAP*) echo "arm64 b2contend: same: the run trapped"; exit 1 ;;
esac
# The line is built from what this run measured, not from what the model did last time: if a shared reservation
# lands, these values change and the characterization changes with them, which is the point of keeping it out of
# the pass criteria.
t0=$(awk '/^thread 0 / { for (i = 1; i <= NF; i++) if ($i == "x0") print $(i + 1) }' "$work/last-same.out")
t1=$(awk '/^thread 1 / { for (i = 1; i <= NF; i++) if ($i == "x0") print $(i + 1) }' "$work/last-same.out")
counter=$(grep '^region ' "$work/last-same.out" | awk '{print $3}')
echo "arm64 b2contend: same address: store-exclusive statuses 0x$t0 and 0x$t1, counter 0x$counter"
# The shared reservation is what this asserts now: two threads over one address cannot both store-exclusively,
# so exactly one status is zero and the other is one (docs/DECISIONS.md entry 263).
[ $((0x$t0 + 0x$t1)) -eq 1 ] || { echo "arm64 b2contend: same: the two store-exclusives did not come out one success and one failure: 0x$t0 and 0x$t1"; exit 1; }

# disjoint: each thread increments its own word 128 bytes from the other's, so neither can reach the other's
# reservation for any granule up to 64 bytes, and both counters are 1.
out=$(run disjoint 2)
grep -q "^thread 0 tpidr 0000000000001000 x0 0000000000000000" "$work/last-disjoint.out" || { echo "arm64 b2contend: disjoint: thread 0's store did not succeed"; exit 1; }
grep -q "^thread 1 tpidr 0000000000001020 x0 0000000000000000" "$work/last-disjoint.out" || { echo "arm64 b2contend: disjoint: thread 1's store did not succeed"; exit 1; }
region=$(grep '^region ' "$work/last-disjoint.out")
[ "$(echo "$region" | awk '{print $3}')" = "0000000000000001" ] || { echo "arm64 b2contend: disjoint: the counter at 0x1000 is not 1"; echo "$region" | cut -c1-120; exit 1; }
[ "$(echo "$region" | awk '{print $19}')" = "0000000000000001" ] || { echo "arm64 b2contend: disjoint: the counter at 0x1080 is not 1"; echo "$region" | cut -c1-160; exit 1; }
nonzero=$(echo "$region" | awk '{n=0; for (i=3; i<=NF; i++) if ($i != "0000000000000000") n++; print n}')
# Four non-zero words: the two counters, and the two words the harness seeds for the threads' own blocks.
[ "$nonzero" = "4" ] || { echo "arm64 b2contend: disjoint: the region holds $nonzero non-zero words, not 4"; exit 1; }
echo "arm64 b2contend: disjoint addresses 128 bytes apart, both stores succeeded, each counter is 1 and nothing else changed"

# self: the plain store clears the thread's own monitor, so the store-exclusive fails and the counter holds 7.
out=$(run self 1)
grep -q "^thread 0 tpidr 0000000000001000 x0 0000000000000001" "$work/last-self.out" || { echo "arm64 b2contend: self: the store-exclusive did not fail"; exit 1; }
grep -q "^region 0000000000001000 0000000000000007" "$work/last-self.out" || { echo "arm64 b2contend: self: the counter does not hold the plain store"; exit 1; }
echo "arm64 b2contend: a plain store cleared the monitor, the store-exclusive failed with status 1"

# crossthread: thread 0 claims 0x1000, thread 1 stores to it, and thread 0's store-exclusive must then fail.
# The round robin puts those three in that order, so the case is a measurement of the shared reservation rather
# than of a schedule it hopes for (docs/DECISIONS.md entry 263).
out=$(run crossthread 2)
grep -q "^thread 0 tpidr 0000000000001000 x0 0000000000000001 x1 0000000000000000 x2 0000000000000001" "$work/last-crossthread.out" || { echo "arm64 b2contend: crossthread: thread 0's store-exclusive did not fail after the other thread's store"; cat "$work/last-crossthread.out"; exit 1; }
echo "arm64 b2contend: a claim in one thread, a store from another, and the store-exclusive fails with status 1"

echo "arm64 b2contend: four asserted schedules; no concurrency and no ordering claim"
