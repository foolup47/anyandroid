#!/usr/bin/env bash
# Every workflow file has to load the way GitHub loads it. A file with two identical keys in one mapping is rejected
# whole, with zero jobs, and PyYAML's default loader hides that by keeping the last one - which is how a step with
# four `run:` lines sat in this repository while every parity check passed (docs/DECISIONS.md entry 294).
set -euo pipefail
cd "$(dirname "$0")/.."

out=$(python3 scripts/workflow-dup-keys.py .github/workflows) || {
  echo "workflow yaml: a workflow file GitHub would reject"
  echo "$out"
  exit 1
}
echo "$out"
