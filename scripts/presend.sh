#!/usr/bin/env bash
# What to run before a bundle is sent, on the host that cuts it (docs/DECISIONS.md entry 937).
#
# Why this exists: 937's bundle went out with two compile errors, and the re-cut went out with a segfault in the `init`
# example that the gate runs as a row on this very host. Both were findable here, in minutes, and neither was found because
# the pre-flight was a list in somebody's head and it did not include the rows the cut could break. The last four bundles
# each spent a run on something a local command catches.
#
# The rows are read out of scripts/gate.sh rather than copied here, so a row added there is run here: the copy is the
# defect this tree keeps meeting. This is not the gate and it does not claim to be: it runs the compiler checks and every
# row that runs an example, because a loader or runtime change breaks the examples before it breaks anything else. The gate
# log is still the CI run's to write.
#
#   bash scripts/presend.sh            -> runs everything, prints one line per check, exits on the first failure
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# The log this script writes is what scripts/bundle.sh reads before it cuts: a pre-flight nobody is required to run is a
# pre-flight that does not fire, and the first cut after the refusals row was added here went out carrying a word that row
# would have caught, because this script was never run for it (docs/DECISIONS.md entry 942).
mkdir -p target
: > target/presend.log
exec > >(tee -a target/presend.log) 2>&1

echo "presend: fmt"
cargo fmt --all -- --check

echo "presend: clippy, all targets, warnings refused"
cargo clippy --all-targets -- -D warnings

echo "presend: the Windows target, check only"
cargo check --target x86_64-pc-windows-msvc

echo "presend: the crate tests"
cargo test -q

rows=$(grep -cE '^step_linux .*--example' scripts/gate.sh)
echo "presend: $rows example row(s), read out of scripts/gate.sh"
n=0
while IFS= read -r cmd; do
  n=$((n + 1))
  echo "presend: row $n/$rows: $cmd"
  bash -c "$cmd" > /tmp/presend-row-$n.log 2>&1 || {
    echo "presend: row $n FAILED, last 5 lines:"
    tail -5 /tmp/presend-row-$n.log | sed 's/^/  /'
    exit 1
  }
  tail -1 /tmp/presend-row-$n.log | sed 's/^/  /'
done < <(grep -E '^step_linux .*--example' scripts/gate.sh | sed -E 's/^step_linux "[^"]*" //')
echo "presend: $n of $rows example row(s) passed"

# The refusals list, asked of the arms. Three cuts today went out carrying a word that list still called unsupported after
# the cut made it execute, and the gate found each one after the bundle had gone: a list that has to move with the code is
# exactly what a pre-flight is for (docs/DECISIONS.md entry 940). The row is read out of scripts/gate.sh like the example
# rows above, so a gate that renames it fails here rather than being skipped.
refusal=$(grep -E '^step .*row-arm64-refusals\.sh' scripts/gate.sh | head -1 | sed -E 's/^step //')
if [ -z "$refusal" ]; then
  echo "presend: FAILED: scripts/gate.sh carries no row-arm64-refusals step, so the list was not asked here"
  exit 1
fi
echo "presend: the refusals list, asked of the arms: $refusal"
bash -c "$refusal" > /tmp/presend-refusals.log 2>&1 || {
  echo "presend: the refusals list FAILED, last 8 lines:"
  tail -8 /tmp/presend-refusals.log | sed 's/^/  /'
  exit 1
}
tail -1 /tmp/presend-refusals.log | sed 's/^/  /'
echo "presend: the refusals list is asked of the arms and every word in it is refused"
# The tree this run measured, so a bundle cut from a different tree refuses rather than trusting a log about another one.
echo "presend: tree $(python3 scripts/entry-tree-recipe.py HEAD | tr ' ' ' ')"
