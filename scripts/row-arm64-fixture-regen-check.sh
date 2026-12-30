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
case "$(uname -s 2>/dev/null || echo unknown)" in
  Linux) ;;
  *)
    # A skip, not a pass with a line saying it measured nothing: the gate summary is the line a reader actually reads, and a
    # row that measured nothing has to appear in it as a skip rather than inside a count of passes
    # (docs/DECISIONS.md entries 884 and 886).
    echo "regen check: skipped, the oracle this rung installs is the Linux rows' and this host is $(uname -s 2>/dev/null || echo unknown)"
    exit 0
    ;;
esac
set +e
out=$(bash scripts/arm64-fixture-regen.sh sp-sweep --check 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/regen check: /'
case "$rc" in
  0)
    echo "regen check: ok: the write path rebuilds sp-sweep's bytes, symbols and golden from the committed source and reproduces all three"
    ;;
  77)
    # The check found no assembler on this host, which is a skip and not a pass: the row says so in the gate's own form.
    echo "regen check: skipped, this host has no AArch64 assembler, so the write path cannot be measured here"
    ;;
  *)
    echo "regen check: FAILED: the write path does not reproduce the fixture it stands on, so it cannot be trusted with a changed source"
    exit 1
    ;;
esac
