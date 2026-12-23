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
  echo "arm64 frontier: skipped: the pinned object could not be fetched, so no frontier was measured"
  exit 0
}
out=$(cargo run -q -p anyandroid-arm64 --example frontier -- "$obj" JNI_OnLoad 20000 2>/dev/null) || {
  echo "arm64 frontier: FAILED: the example did not run; its own words:" >&2
  cargo run -q -p anyandroid-arm64 --example frontier -- "$obj" JNI_OnLoad 20000 2>&1 | tail -5 >&2
  exit 1
}
printf '%s\n' "$out" | sed 's/^/arm64 frontier: /'
