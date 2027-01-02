#!/usr/bin/env bash
# The checks a bundle needs that are cheap, local, and were each found the hard way by a forty-minute cycle.
#
# Why a script rather than a habit: every stop after the first in entry 923 was a reference that had to move with the content,
# and four of the nine were reachable here in seconds - formatting, a fixture directory whose pins were left behind, a
# hand-kept list that still named a word the decoder now executes, and a doubled blank line inside an old entry. A check that
# only CI runs is a check nobody runs before shipping.
#
#   scripts/pre-bundle.sh [--quiet]
#
# Exits non-zero and names the check that failed. It is a superset test: row-pre-bundle-list.sh asserts this list covers
# every check the workflow runs before the gate, so a check added there and not here reds rather than silently missing.
set -Eeuo pipefail
cd "$(dirname "$0")/.."
quiet=0
[ "${1:-}" = "--quiet" ] && quiet=1
failures=0
run() {  # run <label> <command...>
  local label=$1; shift
  local out rc=0
  out=$("$@" 2>&1) || rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "pre-bundle: FAILED: $label (exit $rc)"
    printf '%s\n' "$out" | tail -5 | sed 's/^/pre-bundle:   /'
    failures=$((failures + 1))
  else
    [ "$quiet" -eq 1 ] || echo "pre-bundle: ok: $label"
  fi
}
run "formatting" cargo fmt --all -- --check
for d in fixtures/arm64/*/prebuilt; do
  [ -f "$d/pins.txt" ] || continue
  run "pins $d" bash -c "cd '$d' && sha256sum -c pins.txt >/dev/null"
done
run "the unsupported list" bash scripts/row-arm64-refusals.sh
# A workflow that cannot parse produces runs with no jobs and no failure anyone reads, which is the worst shape of green
# (docs/DECISIONS.md entry 934).
run "the workflow files" bash scripts/row-workflow-parse.sh
run "pipe closure" python3 scripts/pipe-closure.py --strict
run "citations" bash scripts/row-entry-citations.sh
run "the record change is an append" python3 scripts/record-edit-guard.py --base "$(git rev-parse HEAD^)"
python3 scripts/row-entry-numstat.py
# The newest entry's shape and its cold-gate declaration, the two things 925's landing found missing after the code
# gate had already passed (docs/DECISIONS.md entry 926).
bash scripts/row-entry-structure.sh
python3 scripts/entry-cold-gate.py
run "the record's diff scope" python3 scripts/pre-bundle-doc-scope.py "${PRE_BUNDLE_BASE:-origin/main}"
if [ "$failures" -ne 0 ]; then
  echo "pre-bundle: $failures check(s) failed"
  exit 1
fi
[ "$quiet" -eq 1 ] || echo "pre-bundle: every local check passed"
