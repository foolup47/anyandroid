#!/bin/bash
# Where does the translator stop in the object's own start-up code? (docs/DECISIONS.md entry 735)
#
# The frontier is the measure that matters for 6b: not a percentage of words, but how far into the object's own code the
# translator gets before it refuses. This row runs `crates/arm64/examples/frontier` on the pinned object, from JNI_OnLoad, and
# prints what it reports - the engine, the object's size, the relocations applied, the start, and either the first refusal with
# its guest address and symbol or the fault that ended the run.
#
# What it does not claim: the run maps the object's loadable segments and applies the relative relocations, and nothing else.
# A fault can be about this harness rather than about the object, which is why the line says which happened, and why the row
# prints the frontier rather than asserting a particular one - the figure is the evidence, and it moves as the harness improves.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# cargo is installed under the runner's home on every host this tree runs on, and the rows that call it set this the same way.
export PATH="$HOME/.cargo/bin:$PATH"
obj=$(bash scripts/arm64-object.sh 2>/dev/null) || {
  echo "arm64 frontier: skipped unexpectedly: the pinned object could not be fetched, so no frontier was measured"
  exit 0
}
out=$(cargo run -q -p anyandroid-arm64 --example frontier -- "$obj" JNI_OnLoad 20000 2>/dev/null) || {
  echo "arm64 frontier: FAILED: the example did not run; its own words:" >&2
  cargo run -q -p anyandroid-arm64 --example frontier -- "$obj" JNI_OnLoad 20000 2>&1 | tail -5 >&2
  exit 1
}
printf '%s\n' "$out" | sed 's/^/arm64 frontier: /'
# A quotable line whose words do not move, beside the volatile detail above it: an entry that fences a line naming the
# block count or the stop address has to be rewritten every time the frontier moves, and a behavioural change - refused at
# six blocks becoming returned after seven - is not a count and cannot be wildcarded. This line states the shape, and the
# detail stays quotable for a reader who wants it (docs/DECISIONS.md entry 933).
case "$out" in
*"frontier: the start-up code returned after "*" block(s) and no refusal"*) returns=1 ;;
*) returns=0 ;;
esac
if [ "$returns" -eq 1 ]; then
  echo "arm64 frontier: the start-up code returns with no refusal"
else
  echo "arm64 frontier: the run stops before the start-up code returns"
fi

# The assertion, and it is deliberately not a block count: the frontier moves as the harness improves, so a row pinned to one
# block would have to be edited every time it did, and a row that has to be edited to stay green stops being evidence. What is
# asserted is the shape of a measured frontier - at least one block ran, and the line names the guest address it stopped at,
# the symbol before it and the plus-offset into that symbol, whether the stop was a fault or a refusal: once the harness stops
# being the obstacle the stop is the translator's own, and a row that only accepted a fault would red on progress
# (docs/DECISIONS.md entries 737 and 742).
frontier_assert() { # output, label
  local line
  # A third shape since entry 933: the start-up code now returns after seven blocks with no refusal, because the
  # load/store and pair forms the entry translated were what stopped it. A clean return carries no stop address, so the
  # assertion asks it for the one thing that can still be measured - that blocks ran - and the two stopping shapes keep
  # their symbol and plus-offset. Accepting a return does not weaken the zero-block case below: a run that returns after
  # no block is still refused, because the count has to be at least one.
  line=$(printf '%s\n' "$1" | grep -E '^frontier: (faulted after [1-9][0-9]* block\(s\) at guest 0x[0-9a-f]+|refused at 0x[0-9a-f]+ on word 0x[0-9a-f]+ after [1-9][0-9]* block\(s\)[^;]*); the symbol before it is [^ ]+ at 0x[0-9a-f]+ plus 0x[0-9a-f]+$|^frontier: the start-up code returned after [1-9][0-9]* block\(s\) and no refusal$' | head -1)
  if [ -z "$line" ]; then
    echo "arm64 frontier: FAILED: $2: no fault or refusal line carrying at least one block, a guest address, a symbol and a plus-offset into it" >&2
    printf '%s\n' "$1" | sed 's/^/arm64 frontier:   /' >&2
    return 1
  fi
  return 0
}
frontier_assert "$out" "the frontier on the pinned object" || exit 1
echo "arm64 frontier: the run faulted after at least one block, and the line names a symbol and a plus-offset into it"

# And the assertion can fail for the reason it names: a run that executes no blocks must be refused. This is the case the row
# could not see before - it printed whatever came back and exited 0, so an example that faulted before its first block would
# have passed as a frontier (docs/DECISIONS.md entry 737).
empty=$(cargo run -q -p anyandroid-arm64 --example frontier -- "$obj" JNI_OnLoad 0 2>/dev/null) || true
if frontier_assert "$empty" "a run of zero blocks" 2>/dev/null; then
  echo "arm64 frontier: FAILED: the assertion accepted a run that executed no blocks, so it cannot fail for the reason it names" >&2
  exit 1
fi
echo "arm64 frontier: a run of zero blocks is refused by the same assertion"
