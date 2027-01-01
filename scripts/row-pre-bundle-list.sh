#!/usr/bin/env bash
# The pre-bundle script's list is a superset of the cheap checks the workflow runs before the gate.
#
# Why: pre-bundle.sh is worth nothing if the workflow grows a check it does not carry, and a hand-kept list of "the checks
# worth running locally" goes stale the moment someone adds a step - which is the same failure as the unsupported list that
# named eleven words the decoder executed (docs/DECISIONS.md entry 923). So the list is compared against the workflow rather
# than trusted: every cheap, local step before the gate has to appear in the script, and this row names the ones that do not.
set -Eeuo pipefail
cd "$(dirname "$0")/.."
failures=0
fail() { echo "pre-bundle list: FAILED: $1"; failures=$((failures + 1)); }

workflow=.github/workflows/ci.yml
[ -f "$workflow" ] || { echo "pre-bundle list: skipped, no $workflow here"; exit 0; }
[ -f scripts/pre-bundle.sh ] || { fail "scripts/pre-bundle.sh is missing"; echo "pre-bundle list: 1 failure(s)"; exit 1; }

# The list is declared once, in the workflow, and compared here: a marker line per check that has to be runnable locally
# before a bundle. Reading the workflow's steps instead was tried first and does not work - the job runs its rows through
# scripts/ci-log.sh one at a time, so there is no single gate step to be "before", and a shape-based match caught unrelated
# steps. A marker is a declaration with one home, which is the property that matters (docs/DECISIONS.md entry 923).
mapfile -t checks < <(sed -n 's/^# pre-bundle-check: *//p' "$workflow")
count=${#checks[@]}
if [ "$count" -eq 0 ]; then
  fail "the workflow declares no pre-bundle check, so this row compared an empty list"
fi
missing=0
for c in "${checks[@]}"; do
  if grep -qF -- "$c" scripts/pre-bundle.sh; then
    :
  else
    case "$c" in
      bash\ scripts/row-arm64-fixture-pins.sh) grep -qF 'sha256sum -c pins.txt' scripts/pre-bundle.sh || { echo "pre-bundle list: not in pre-bundle.sh: $c"; missing=$((missing+1)); } ;;
      *) echo "pre-bundle list: not in pre-bundle.sh: $c"; missing=$((missing+1)) ;;
    esac
  fi
done
echo "pre-bundle list: $count declared pre-bundle check(s), $missing of them absent from scripts/pre-bundle.sh"
[ "$missing" -eq 0 ] || fail "the pre-bundle script is missing $missing check(s) the workflow declares"
if [ "$failures" -ne 0 ]; then echo "pre-bundle list: $failures failure(s)"; exit 1; fi
echo "pre-bundle list: every cheap check the workflow runs before the gate is in scripts/pre-bundle.sh"
