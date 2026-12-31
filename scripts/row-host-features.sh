#!/bin/bash
# Does the runtime refuse a host that lacks the feature its emitted code needs, and only such a host?
#
# The defect this exists for: the translator emits SSE4.1 on the arithmetic path - `pcmpeqq` in the default-NaN rule that
# every fadd, fsub, fmul and fdiv carries - and on a host without SSE4.1 that opcode is not reserved. It executes as
# something else, the rule compares the wrong bits, and a guest's invalid operation answers a wrong NaN with no other
# symptom. A requirement nothing checks is a requirement that is met only on the host it was written on, so the check runs
# before the first block is built and names the feature (docs/DECISIONS.md entry 901).
#
# The refusal path cannot be driven by finding a CPU without SSE4.1, so the row fabricates the one thing the check reads:
# ANYANDROID_ASSUME_MISSING=sse4.1 makes this process judge itself on a feature set without the bit. Two more legs keep that
# lever honest - the same build without it has to succeed, so the refusal is the fabricated set's doing and not something
# the check does unconditionally, and a value that names something else has to be ignored, so a typo in a row cannot turn
# the check into a refusal of every host.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

blob=fixtures/arm64/b4b/prebuilt/cases.text
[ -f "$blob" ] || { echo "host features: no fixture blob at $blob"; exit 1; }

cargo build -q -p anyandroid-arm64 --example hostcheck

run() {
  local assume=$1
  if [ -n "$assume" ]; then
    ANYANDROID_ASSUME_MISSING="$assume" ./target/debug/examples/hostcheck "$blob" 0x0 2>/dev/null
  else
    ./target/debug/examples/hostcheck "$blob" 0x0 2>/dev/null
  fi
}

# 1. A feature set without the bit is refused before anything is translated, by name.
out=$(run sse4.1)
grep -q 'refused: HostFeature' <<<"$out" \
  || { echo "host features: a host without sse4.1 was not refused: $out"; exit 1; }
grep -q 'sse4.1' <<<"$out" \
  || { echo "host features: the refusal did not name the feature: $out"; exit 1; }
grep -q '^built ' <<<"$out" \
  && { echo "host features: the refused build still produced code: $out"; exit 1; }
echo "host features: a feature set without sse4.1 is refused by name and produces no code"

# 2. This host reports the feature, so the same build succeeds: the refusal above is the fabricated set's doing.
out=$(run "")
grep -q 'refused' <<<"$out" \
  && { echo "host features: this host refused a build it should accept: $out"; exit 1; }
grep -q '^built ' <<<"$out" \
  || { echo "host features: this host produced no code for the fixture: $out"; exit 1; }
echo "host features: this host reports sse4.1 and the same build produces code"

# 3. A lever that names something else is ignored rather than treated as "assume everything is missing".
out=$(run avx512)
grep -q 'refused' <<<"$out" \
  && { echo "host features: a value naming another feature turned the check into a refusal: $out"; exit 1; }
grep -q '^built ' <<<"$out" \
  || { echo "host features: a value naming another feature stopped the build: $out"; exit 1; }
echo "host features: a fabricated set naming another feature is ignored, so a typo cannot refuse every host"
