#!/usr/bin/env bash
# A row that reads the gate's log takes the path the gate wrote, not a path it guessed (docs/DECISIONS.md entries 499, 500).
#
# Three times this week a row went green on the host that cut the bundle and red on the runner, because it rested on
# something that host happened to have: `target/` existing, the Windows target being installed, and `target/gate.log`
# existing when the CI job exports `GATE_LOG=target/gate-ci.log`. The first two were fixed one at a time; this is the
# general form of the third - a script that hands the gate's log to a checker has to name `$GATE_LOG`, so the runner's path
# and the host's path are the same path by construction rather than by luck.
#
# Two exclusions, by identity rather than by pattern: `scripts/entry-blocks.py` and `scripts/entry-blocks-a5.sh` are the
# checker, not a reader. A pattern like `scripts/entry-blocks*` would also wave through a future `entry-blocks-helper.sh`
# that does read a log, which is the silence this row exists to prevent.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "gate log readers: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
# The mutant is a file in scripts/ itself, so it is cleaned up by the trap rather than after the nested run: a row killed
# between writing it and removing it would leave a fake reader where the next scan of the tree would find it
# (docs/DECISIONS.md entry 501).
fake=scripts/row-gate-log-readers-mutant.sh
trap 'rm -f "$fake"; rm -rf "$work"' EXIT

# Every script that hands a log to the entry-block checker, except the checker itself and any script that builds its own
# synthetic log for a self-test (an invocation whose log path is under $work).
readers=()
seen=""
for path in scripts/*.sh; do
  case "$path" in
    scripts/entry-blocks.py|scripts/entry-blocks-a5.sh) continue;;
  esac
  invocations=$(grep -E "entry-blocks(\.py|-a5\.sh) " "$path" 2>/dev/null || true)
  [ -n "$invocations" ] || continue
  grep -qv '\$work/' <<<"$invocations" || continue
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

# The mutation is a fake reader in scripts/ itself, where the loop above will see it: a row that hands the checker a log and
# never names GATE_LOG. A copy under $work would prove only that a copy was written, because the loop never looks there. The
# nested run is marked so it does not build a mutant of its own, and the file is removed either way.
if [ -z "${GATE_LOG_READERS_NESTED:-}" ]; then
  cat > "$fake" <<'FAKE'
#!/usr/bin/env bash
# A reader that hands the checker a log it chose for itself: the shape this row refuses.
python3 scripts/entry-blocks.py docs/DECISIONS.md target/gate.log --kind log --entry 147
FAKE
  nested=$(GATE_LOG_READERS_NESTED=1 bash "$0" 2>&1 || true)
  rm -f "$fake"
  if grep -q "row-gate-log-readers-mutant.sh hands the entry-block checker a log but never names GATE_LOG" <<<"$nested"; then
    echo "gate log readers: a fake reader in scripts/ that names no GATE_LOG is refused by name, so the rule is load-bearing"
  else
    fail "a fake reader in scripts/ that names no GATE_LOG was not refused, so the rule above is not the one this row measures with"
  fi
fi

if [ "$failures" -ne 0 ]; then
  echo "gate log readers: verdict - $failures check(s) failed"
  exit 1
fi
echo "gate log readers: every script that hands the gate's log to the entry-block checker takes it from GATE_LOG, so the runner's log and the host's log are the same path"
