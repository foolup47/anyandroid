#!/bin/bash
# Does a guest rounding mode stay in the guest?
#
# The defect this exists for: the FPCR rounding mode is now applied by syncing MXCSR from FPCR at block entry and at every
# `msr fpcr`, and restoring the host's value in the epilogue. MXCSR is process state, so a guest mode that leaked would be a
# wrong answer in the host runtime's own floating point - somewhere no test of the guest looks. The restore is therefore
# proved by reading MXCSR back, not by asserting it in an entry (docs/DECISIONS.md entry 900).
#
# Two cases, because a restore alone proves nothing: the guest result has to be the one the mode asks for, and the host's
# register has to be the value it had before the block ran.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
blob=fixtures/arm64/b4b/prebuilt/cases.text
syms=fixtures/arm64/b4b/prebuilt/cases.syms
inputs=(7ff8000000000001 7ff0000000000002 3ff0000000000000 4008000000000000 1 8000000000000000 7ff0000000000000 3fd5555555555555)

cargo build -q -p anyandroid-arm64 --example mxcsr

run() {
  local case_name=$1 at
  at=$(awk -v n="$case_name" '$1==n{print $2}' "$syms")
  [ -n "$at" ] || { echo "fpcr mxcsr: the fixture has no case $case_name"; exit 1; }
  ./target/debug/examples/mxcsr "$blob" "0x$at" "${inputs[@]}"
}

# 1. The guest asks for round-toward-zero: the conversion must be the truncated one, and the host's register must come back.
out=$(run case_fcvt_rz)
grep -q 'guest result x0 0x3eaaaaaa' <<<"$out" \
  || { echo "fpcr mxcsr: the guest's round-toward-zero mode did not reach the conversion: $out"; exit 1; }
grep -q "the host's mxcsr is the value it was" <<<"$out" \
  || { echo "fpcr mxcsr: the host's mxcsr was not restored after a guest mode was set: $out"; exit 1; }
echo "fpcr mxcsr: a guest rounding mode reaches the conversion (0x3eaaaaaa, not 0x3eaaaaab) and the host's mxcsr is restored"

# 2. The other mode asks for the same conversion rounded up: the two answers differ, so the first case measured the mode
# rather than a value both modes agree on.
out2=$(run case_fcvt_rp)
grep -q 'guest result x0 0x3eaaaaab' <<<"$out2" \
  || { echo "fpcr mxcsr: round-up did not give the other answer, so the first case proves nothing about the mode: $out2"; exit 1; }
grep -q "the host's mxcsr is the value it was" <<<"$out2" \
  || { echo "fpcr mxcsr: the host's mxcsr was not restored under round-up: $out2"; exit 1; }
echo "fpcr mxcsr: round-up gives 0x3eaaaaab where round-toward-zero gives 0x3eaaaaaa, and the host's mxcsr is restored both ways"
