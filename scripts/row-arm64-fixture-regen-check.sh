#!/usr/bin/env bash
# The regeneration path, checked against the fixture it is standing on.
#
#   scripts/row-arm64-fixture-regen-check.sh
#
# A regenerator that cannot reproduce the bytes it is standing on cannot be trusted to produce new ones, and the failure
# this row exists for is the one that already happened: the write run rebuilt nothing, the pins were then written over the
# bytes it had not rebuilt, and the fixture reported a regeneration it had not done. So this runs the write path with the
# source unchanged and requires every artifact in the fixture directory to come back byte for byte the same, which is
# scripts/arm64-fixture-regen.sh --check (docs/DECISIONS.md entry 885).
#
# It runs on Linux only, because the rung it checks installs its oracle there; the host it does not run on is named rather
# than skipped in silence, which is the shape the other arm64 rows use (docs/DECISIONS.md entry 689).
set -Eeuo pipefail
cd "$(dirname "$0")/.."
platform=$(uname -s 2>/dev/null || echo unknown)
if [ "$platform" != Linux ]; then
  echo "regen check: skipped, the oracle this rung installs is the Linux rows' and this host is $platform"
  exit 0
fi
if out=$(bash scripts/arm64-fixture-regen.sh sp-sweep --check 2>&1); then
  printf '%s\n' "$out" | sed 's/^/regen check: /'
  echo "regen check: ok: the write path rebuilds sp-sweep's bytes, symbols and golden from the committed source and reproduces all three"
else
  printf '%s\n' "$out" | sed 's/^/regen check: /'
  echo "regen check: FAILED: the write path does not reproduce the fixture it stands on, so it cannot be trusted with a changed source"
  exit 1
fi
