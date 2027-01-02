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
