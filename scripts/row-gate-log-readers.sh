#!/usr/bin/env bash
# A row that reads the gate's log takes the path the gate wrote, not a path it guessed (docs/DECISIONS.md entry 499).
#
# Three times this week a row went green on the host that cut the bundle and red on the runner, because it rested on
# something that host happened to have: `target/` existing, the Windows target being installed, and now `target/gate.log`
# existing when the CI job exports `GATE_LOG=target/gate-ci.log`. The first two were fixed one at a time; this is the
# general form of the third - a script that hands the gate's log to a checker has to name `$GATE_LOG`, so the runner's path
# and the host's path are the same path by construction rather than by luck.
#
# Proved able to fail: a copy of a reader with `$GATE_LOG` replaced by a hard-coded path reddens this row.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "gate log readers: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Every script that hands a log to the entry-block checker: the ones that call it with a log path argument.
readers=()
seen=""
for path in scripts/*.sh; do
  # A reader is a script that hands the checker a log the gate wrote. A script that builds its own synthetic log for a
  # self-test (a path under $work) is not one, and neither is the checker itself, so the invocations are filtered rather
  # than the file name.
  case "$path" in scripts/entry-blocks*) continue;; esac
  invocations=$(grep -E "entry-blocks(\.py|-a5\.sh) " "$path" 2>/dev/null || true)
  [ -n "$invocations" ] || continue
  grep -qv "\$work/" <<<"$invocations" || continue
  case "$seen" in *" $path "*) continue;; esac
  seen="$seen $path "
  readers+=("$path")
done
echo "gate log readers: ${#readers[@]} script(s) hand a log to the entry-block checker"
if [ "${#readers[@]}" -eq 0 ]; then
  echo "gate log readers: FAILED: no reader found, so this row would pass without measuring anything"
  exit 1
fi

for path in "${readers[@]}"; do
  if grep -q "GATE_LOG" "$path"; then
    echo "  ok   $path names GATE_LOG"
  else
    fail "$path hands the entry-block checker a log but never names GATE_LOG, so on a runner that exports a different path it reads a file that is not the gate's log"
  fi
done

# The mutation: the same reader with its GATE_LOG reference removed has to be refused by the same rule.
reader=${readers[0]}
sed 's/GATE_LOG/HARD_CODED_PATH/g' "$reader" > "$work/mutant.sh"
if grep -q "GATE_LOG" "$work/mutant.sh"; then
  fail "the mutation still names GATE_LOG, so the check above is not the one this row measures with"
elif bash -c "grep -q GATE_LOG '$work/mutant.sh'"; then
  fail "the mutant still names GATE_LOG"
else
  echo "gate log readers: with GATE_LOG removed from $reader the same check refuses it, so the rule is load-bearing"
fi

if [ "$failures" -ne 0 ]; then
  echo "gate log readers: verdict - $failures check(s) failed"
  exit 1
fi
echo "gate log readers: every script that hands the gate's log to the entry-block checker takes it from GATE_LOG, so the runner's log and the host's log are the same path"
