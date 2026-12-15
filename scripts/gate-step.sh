# The gate's step function and its counters, in one place because two things read them: the gate itself, and the row
# that proves the counting works (scripts/row-gate-skip-count.sh). A counter nothing tests is a number an entry quotes
# on trust (docs/DECISIONS.md entry 285).
#
# A row declares a skip by printing one line of the form "<row name>: skipped, <reason>"; the count is read from the
# rows' own output, so it cannot drift from the rows.
rows=0
skipped=0
skipped_names=""
# A failing row is counted and recorded, not raised: with `set -e` in the gate, returning non-zero from here stopped the
# run at the first red row, so one red row hid every row after it. The Windows job did exactly that on the thunk row and
# the gate never reached row parity or the tree-hash row (docs/DECISIONS.md entry 429).
failed=0
failed_names=""

# A setup command that fails must not end the run: the gate runs under `set -euo pipefail`, so a bare mkdir or rm that
# failed stopped the script before gate_summary printed anything, which is the same single-exit defect as a failing row
# (docs/DECISIONS.md entries 429 and 430). It is recorded and reported by the summary like a row.
gate_setup() {
  local description=$1
  shift
  if ! "$@"; then
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }setup: $description"
    echo "==== FAILED (setup): $description" | tee -a "${GATE_LOG:-/dev/stdout}"
  fi
}

# A setup command that fails is recorded and the run continues; the line itself keeps its own shape (a removal still
# begins with `rm `) because scripts/row-fetch-inputs.sh reads those lines and treats a removal as not a read.
setup_failed() {
  failed=$((failed + 1))
  failed_names="${failed_names:+$failed_names; }setup: $1"
  echo "==== FAILED (setup): $1" | tee -a "${GATE_LOG:-/dev/stdout}"
}

step() {
  rows=$((rows + 1))
  echo "==== $*" | tee -a "$GATE_LOG"
  local out rc names
  out=$(mktemp)
  set +e
  # Three destinations on purpose: the log the guards read, the console a CI run shows, and a file this function can
  # read afterwards. Before this, the row's output went to the log and to a temp file only, so a failing CI step printed
  # its `====` header and nothing else - which is what made a clippy exit 101 on Windows unreadable
  # (docs/DECISIONS.md entry 296).
  # A row that hangs costs the whole gate and says nothing, which is worse than a row that fails: the failure names
  # itself and the summary counts it. So every row runs under a wall-clock budget and a row that runs past it is killed
  # and recorded as failed, which turns the next hang into one red line (docs/DECISIONS.md entry 441). `timeout` is not
  # on every host the gate runs on, so the budget applies where the command exists and the row runs unbounded elsewhere
  # rather than the gate refusing to start.
  local budget=${GATE_ROW_BUDGET:-1800}
  if command -v timeout >/dev/null 2>&1; then
    timeout --kill-after=10 "$budget" "$@" 2>&1 | tee -a "$GATE_LOG" | tee "$out"
  else
    "$@" 2>&1 | tee -a "$GATE_LOG" | tee "$out"
  fi
  rc=${PIPESTATUS[0]}
  set -e
  if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then
    echo "==== FAILED (row budget ${budget}s): $*" | tee -a "$GATE_LOG"
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }$* (over ${budget}s)"
  elif [ "$rc" != 0 ]; then
    echo "==== FAILED (exit $rc): $*" | tee -a "$GATE_LOG"
    tail -20 "$out" | tee -a "$GATE_LOG"
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }$*"
  fi
  names=$(sed -n 's/^\([a-z0-9][a-z0-9 _-]*\): skipped,.*/\1/p' "$out" | sort -u | paste -sd', ' -)
  if [ -n "$names" ]; then
    skipped=$((skipped + 1))
    skipped_names="${skipped_names:+$skipped_names, }$names"
  fi
  rm -f "$out"
  # Always zero: the row's exit status is recorded above and reported by gate_summary, so the next row still runs.
  return 0
}

# A step that cannot run on the platform it is on says so and counts as skipped, the same way a row does. Without it a
# Windows run is a wall of red for reasons that have nothing to do with the milestone, and the one red line that matters
# cannot be seen among them (docs/DECISIONS.md entry 292).
step_linux() {
  local reason=$1; shift
  if [ "${ANYANDROID_PLATFORM:-$(uname -s)}" = "Linux" ]; then
    step "$@"
    return
  fi
  local name
  name=$(basename "${1}")
  if [ "$name" = "bash" ]; then
    name=$(basename "${2}" .sh)
  elif [ "$name" = "cargo" ]; then
    local prev="" last=""
    for a in "$@"; do
      if [ "$prev" = "--example" ]; then name="cargo example $a"; fi
      prev=$a
      last=$a
    done
    # A cargo step with no example is named after the object it was pointed at, so two of them cannot read as one.
    [ "$name" = "cargo" ] && name="cargo $(basename "$last" | sed 's/\.[a-z]*$//')"
  fi
  name=$(printf '%s' "$name" | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9 _-]//g; s/  */ /g; s/ $//')
  rows=$((rows + 1))
  skipped=$((skipped + 1))
  skipped_names="${skipped_names:+$skipped_names, }$name"
  { echo "==== $*"; echo "$name: skipped, $reason - this step needs Linux"; } | tee -a "$GATE_LOG"
}

# The gate's last line: what did run, and what did not measure.
gate_summary() {
  if [ "$failed" -ne 0 ]; then
    echo "gate: $rows rows, $skipped skipped, $failed failed: $failed_names"
    return 1
  fi
  if [ "$skipped" -eq 0 ]; then
    echo "gate: all rows passed ($rows rows, 0 skipped)"
  else
    echo "gate: all rows passed ($rows rows, $skipped skipped: $skipped_names)"
  fi
  return 0
}
