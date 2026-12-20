#!/usr/bin/env bash
# Every CI job that runs a row sets GATE_LOG for it, and a job that stops setting it is refused (entry 485).
#
# The defect: four rows were added to `probe-guard`, which sets no job-level `GATE_LOG`, so the job went red for the wiring
# rather than for the rows - the second time in a day that a row landed in a job that could not log it. The checker reads
# every workflow, every job and every step, and requires the log at job level or on the step that runs the row. A mutation
# proves it can fail: a copy of the workflow with the fixture job's job-level GATE_LOG removed is refused, naming the steps.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "ci job logs: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if out=$(python3 scripts/ci-job-logs.py .github/workflows); then
  printf '%s\n' "$out"
else
  printf '%s\n' "$out"
  fail "a job runs rows without GATE_LOG, so the first of them fails for the wiring"
fi

mkdir -p "$work/workflows"
python3 - "$PWD/.github/workflows/native-loader.yml" "$work/workflows/native-loader.yml" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = "      GATE_LOG: ${{ github.workspace }}/native-loader-fixture.log\n"
assert text.count(good) == 1
open(dst, "w", encoding="utf-8").write(text.replace(good, "", 1))
INNER
if out=$(python3 scripts/ci-job-logs.py "$work/workflows" 2>&1); then
  fail "a workflow whose fixture job has no GATE_LOG was accepted, so this check cannot fail for the reason it names"
else
  if grep -q "fixture: .*no GATE_LOG at all" <<<"$out"; then
    echo "ci job logs: mutation - a copy with the fixture job's GATE_LOG removed is refused, naming its unlogged steps"
  else
    fail "the copy was refused, but not by the job-log check: $out"
  fi
fi

# The second mutation: a step that overrides the job's log with /dev/null keeps the name and loses the line, which a
# name-only check would pass (docs/DECISIONS.md entry 486).
mkdir -p "$work/override"
python3 - "$PWD/.github/workflows/native-loader.yml" "$work/override/native-loader.yml" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = "      - name: The shim's four numbers, printed by a row\n        run: bash scripts/ci-log.sh bash scripts/row-shim-versions-numbers.sh\n"
assert text.count(good) == 1
bad = ("      - name: The shim's four numbers, printed by a row\n"
       "        env:\n"
       "          GATE_LOG: /dev/null\n"
       "        run: bash scripts/ci-log.sh bash scripts/row-shim-versions-numbers.sh\n")
open(dst, "w", encoding="utf-8").write(text.replace(good, bad, 1))
INNER
if out=$(python3 scripts/ci-job-logs.py "$work/override" 2>&1); then
  fail "a step overriding GATE_LOG with /dev/null was accepted, so this check reads the name and not the path"
else
  if grep -q "overrides the job's log with /dev/null" <<<"$out"; then
    echo "ci job logs: mutation - a step that overrides the job's log with /dev/null is refused, so the path is what is checked"
  else
    fail "the overriding step was refused, but not for the override: $out"
  fi
fi

if [ "$failures" -ne 0 ]; then
  echo "ci job logs: verdict - $failures check(s) failed"
  exit 1
fi
echo "ci job logs: every job that runs a row sets GATE_LOG for it, and a job that stops setting it is refused by name"
