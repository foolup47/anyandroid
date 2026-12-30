# The gate's step function and its counters, in one place because two things read them: the gate itself, and the row
# that proves the counting works (scripts/row-gate-skip-count.sh). A counter nothing tests is a number an entry quotes
# on trust (docs/DECISIONS.md entry 285).
#
# A row declares a skip by printing one line of the form "<row name>: skipped, <reason>"; the count is read from the
# rows' own output, so it cannot drift from the rows.
# A full pass outlasts the call limit where the bundle is cut, and a pass that cannot be run is not a check
# (docs/DECISIONS.md entry 466). The rows are therefore selectable by range - `GATE_ROWS=51:100 scripts/gate.sh` runs
# rows 51 to 100 of the order this script lists them - and each run's last line says which range it covered, so a set of
# chunk runs can be merged into one summary by scripts/gate-merge.sh. A row outside the range is not run, not counted as
# skipped and not counted as a row: it was not measured here, and the merge is what says it was measured elsewhere.
# The ranges are 1-based and inclusive, and they are row ordinals, not names, so the count is a property of this script
# rather than of a list somebody keeps beside it.
row_first=1
row_last=0
if [ -n "${GATE_ROWS:-}" ]; then
  case "$GATE_ROWS" in
    *:*) row_first=${GATE_ROWS%%:*}; row_last=${GATE_ROWS##*:};;
    *) echo "gate: GATE_ROWS must be A:B, not '$GATE_ROWS'" >&2; exit 2;;
  esac
  case "$row_first$row_last" in
    *[!0-9]*) echo "gate: GATE_ROWS must be two numbers, not '$GATE_ROWS'" >&2; exit 2;;
  esac
fi
seen=0
deferred=0
# The ordinal of the last row this run actually ran, which is what the summary prints. It used to print the range it was
# asked for, so a chunk requested as `126:152` on a 151-row gate printed `chunk rows 126-152` beside its own count of 26
# rows: the summary printed the request rather than the measurement (docs/DECISIONS.md entry 485).
row_last_ran=0
# Whether the next row in the script's order is inside the selected range. Every row asks once, so the ordinal cannot
# drift from the order the rows are written in.
next_row() {
  seen=$((seen + 1))
  [ "$seen" -ge "$row_first" ] || return 1
  if [ "$row_last" != 0 ] && [ "$seen" -gt "$row_last" ]; then return 1; fi
  row_last_ran=$seen
  return 0
}
# A count-only run walks the rows without running any of them, so the number a chunk set has to add up to comes from the
# script rather than from whoever is cutting the bundle (scripts/gate.sh --count).
# The pass sentence this script writes is shared with the merger that adds chunk lines up, so there is one copy of it
# and a change to the clause cannot reach one writer and miss the other (docs/DECISIONS.md entry 894).
. "$(dirname "${BASH_SOURCE[0]}")/gate-sentence.sh"
count_only=${GATE_COUNT_ONLY:-0}
rows=0
skipped=0
skipped_names=""
# A failing row is counted and recorded, not raised: with `set -e` in the gate, returning non-zero from here stopped the
# run at the first red row, so one red row hid every row after it. The Windows job did exactly that on the thunk row and
# the gate never reached row parity or the tree-hash row (docs/DECISIONS.md entry 429).
failed=0
failed_names=""
# A row can run, exit 0 and still print that a measurement did not happen. Those lines were counted as part of a pass, so a
# run whose own log said nine measurements were not made read "all rows passed" with nothing to notice (docs/DECISIONS.md
# entry 894). They are counted here, named, and the summary says them out loud.
notrun=0
notrun_lines=0
notrun_names=""
# Where a row's fault record goes: one directory for the job, one file per row inside it (docs/DECISIONS.md entry 815).
fault_root() {
  printf '%s' "${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
}

# A setup command that fails must not end the run: the gate runs under `set -euo pipefail`, so a bare mkdir or rm that
# failed stopped the script before gate_summary printed anything, which is the same single-exit defect as a failing row
# (docs/DECISIONS.md entries 429 and 430). It is recorded and reported by the summary like a row.
gate_setup() {
  local description=$1
  shift
  [ "$count_only" = 1 ] && return 0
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

# Whether the `timeout` on this host is the GNU one. Windows' `timeout.exe` answers `--version` with an error, so the
# probe is the version banner rather than the command's presence: a gate that believes a different program is its watchdog
# has no watchdog.

step() {
  if ! next_row; then
    deferred=$((deferred + 1))
    return 0
  fi
  if [ "$count_only" = 1 ]; then
    rows=$((rows + 1))
    return 0
  fi
  rows=$((rows + 1))
  # The row's ordinal in the gate's whole order, printed with its header: the log then carries which row of how many ran,
  # so a shipment can be refused for a missing or repeated index without knowing anything about nesting or names
  # (docs/DECISIONS.md entry 745).
  # The ordinal is printed only when the gate itself asks for it. A row that drives this function inside itself - the row
  # budget row does - would otherwise print a second `[1/...]` header into the same log, and a shipment check that reads the
  # ordinals has to be able to tell the gate's rows from a nested run's (docs/DECISIONS.md entry 745).
  if [ "${GATE_ORDINALS:-0}" = 1 ]; then
    echo "==== [${seen}/${gate_total_rows:-?}] $*" | tee -a "$GATE_LOG"
  else
    echo "==== $*" | tee -a "$GATE_LOG"
  fi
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
  # The budget is not one number, because the cost is not one thing. On this host the slowest row in a full pass is
  # `row-entry-figures.sh` at 50 s, then the object-coverage row at 42 s and the java row at 40 s; every other row is
  # under 15 s. A row that compiles is a different animal on a host whose cargo cache is cold, which is the Windows runner:
  # 676's whole Windows job was 7m50s and one cold `cargo` build of the arm64 crate dominates it. So a row whose command
  # line names cargo keeps the half-hour budget every row had before, and a row that does not compile gets ten minutes -
  # fifteen times the slowest one this host has ever printed, and still short enough that a hang names itself in the same
  # coffee break (docs/DECISIONS.md entry 679). GATE_ROW_BUDGET overrides both.
  local budget=${GATE_ROW_BUDGET:-600}
  case "$*" in *cargo*) budget=${GATE_ROW_BUDGET:-1800};; esac
  # The row's own elapsed time, printed by the gate rather than inferred from timestamps: a reader quoting a row's
  # duration should be reading a number the run produced, which is the same rule the entries apply to the lines they
  # quote (docs/DECISIONS.md entry 615).
  local started ended
  started=$(date +%s)
  # One path on every host. The first version asked `timeout --version` whether it was GNU coreutils and used `timeout`
  # where it was and a bash watchdog where it was not, and CI reddened twice over: the banner test rejected a `/usr/bin/timeout`
  # that works, and the fallback it chose piped the row through process substitutions into two `tee`s, so a row that
  # starts long-lived children held the pipe open and the gate sat in it until the budget killed it - 20 of a 25-minute run
  # (docs/DECISIONS.md entry 680). So there is no branch: the row writes to a file, a bash watchdog enforces the budget,
  # and the file is copied to the log and the console afterwards. A file cannot be held open by a grandchild, and nothing
  # here asks which program `timeout` is.
  local expired watchdog row_pid
  expired=$(mktemp)
  # The row runs in its own process group, and the watchdog kills the group rather than the pid: a row that times out
  # otherwise leaves its own children running, and a child that outlives its budget can hold a file, a port or a DLL open
  # for whatever row comes next. `setsid` is not on every host the gate runs on, so where it is missing the row runs as
  # before and the watchdog's kill reaches only the row - stated rather than assumed (docs/DECISIONS.md entry 752).
  # The fault record belongs to the row that wrote it. The workflows set one path for the whole job, and a shared file is a
  # file the next row appends to: on the 801 Windows run five dying rows printed the same `first line`, with the byte size
  # growing 325551, 325551, 326250, 327826, 330216 - one death's first line, reported five times, beside four other deaths
  # (docs/DECISIONS.md entry 815). So every row the gate runs gets its own file, named after the row, and it is removed
  # before the row starts: a record left by an earlier run of the same row on the same host would be the same defect one
  # level down. The workflow's single path stays as the fallback for a row run outside the gate.
  local fault_log
  fault_log="$(fault_root)/fault-$(printf '%s' "$*" | tr -c 'a-zA-Z0-9._-' '-' | sed 's/-\+$//').log"
  rm -f "$fault_log"
  if command -v setsid >/dev/null 2>&1; then
    ANYANDROID_FAULT_LOG="$fault_log" setsid "$@" > "$out" 2>&1 &
  else
    ANYANDROID_FAULT_LOG="$fault_log" "$@" > "$out" 2>&1 &
  fi
  row_pid=$!
  # The watchdog's own fds go to /dev/null. A watchdog that inherits the gate's stdout keeps that pipe open for the whole
  # budget after the gate has finished, so anything reading the gate's output - a `tail`, a CI step, a chunk log being
  # collected - waits out a sleep it has no interest in. That is the shape that made two rows look like 600-second hangs
  # (docs/DECISIONS.md entry 680).
  ( sleep "$budget"; echo expired > "$expired"; kill -TERM -- "-$row_pid" 2>/dev/null || kill -TERM "$row_pid" 2>/dev/null; sleep 5; kill -KILL -- "-$row_pid" 2>/dev/null || kill -KILL "$row_pid" 2>/dev/null ) >/dev/null 2>&1 &
  watchdog=$!
  rc=0
  wait "$row_pid" || rc=$?
  kill "$watchdog" 2>/dev/null || true
  if [ -s "$expired" ]; then rc=124; fi
  rm -f "$expired"
  tee -a "$GATE_LOG" < "$out" > /dev/null
  cat "$out"
  ended=$(date +%s)
  local elapsed=$((ended - started))
  echo "row elapsed ${elapsed} s" | tee -a "$GATE_LOG"
  # A row that dies says where its fault record is, or that there is none and why: the shim's handler writes only when
  # ANYANDROID_FAULT_LOG is set, and six dying rows on Windows produced no record of the access or the offset because nothing
  # said so (docs/DECISIONS.md entry 793). One line here covers every row that dies, including ones that do not exist yet.
  if [ "$rc" != 0 ]; then
    ANYANDROID_FAULT_LOG="$fault_log" bash scripts/fault-record.sh 2>&1 | tee -a "$GATE_LOG"
  fi
  set -e
  if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then
    # One line with the row's name, its budget and how long it actually ran: a timeout in the log has to be
    # distinguishable from a timeout someone remembers, and the same line comes from either watchdog
    # (docs/DECISIONS.md entry 679).
    echo "==== FAILED (row budget ${budget}s, elapsed ${elapsed}s): $*" | tee -a "$GATE_LOG"
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }$* (over ${budget}s, ran ${elapsed}s)"
  elif [ "$rc" != 0 ]; then
    echo "==== FAILED (exit $rc): $*" | tee -a "$GATE_LOG"
    tail -20 "$out" | tee -a "$GATE_LOG"
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }$*"
  fi
  # A skip line is written `<name>: skipped, <reason>` and that comma is the convention, but a row that writes
  # `<name>: skipped: <reason>` is saying the same thing and the summary must count it either way (docs/DECISIONS.md
  # entry 680).
  names=$(sed -n 's/^\([a-z0-9][a-z0-9 _-]*\): skipped[,:].*/\1/p' "$out" | sort -u | paste -sd', ' -)
  if [ -n "$names" ]; then
    skipped=$((skipped + 1))
    skipped_names="${skipped_names:+$skipped_names, }$names"
  fi
  # A skip that removes a measurement is not a skip. A row that was meant to run on this host and did not, because something
  # it depends on failed, says `skipped unexpectedly, <reason>`; that is a failure of the run, and it is counted as one. The
  # enumerated skips - the row needs Windows and this host is Linux - keep saying `skipped,` and still pass, because making
  # every skip a failure would red a Windows gate on its 83 legitimate ones and the signal would be worth nothing
  # (docs/DECISIONS.md entries 748 and 751). This hole cost two readings in one night: control-stops left a failing list by
  # skipping, and then skipped again on the one host where its measurement exists.
  # An unexpected skip that names the environment is a different fact from one that does not. A row whose pinned input could
  # not be fetched has lost nothing this tree did: the network is not the code, and counting it as a failure puts a red line
  # in the summary that says "the gate failed" about a run where nothing failed. It is printed with its own reason and counted
  # as a skip, and a bare `skipped unexpectedly` still counts as a failure, so the protection entries 748 and 751 bought is
  # kept (docs/DECISIONS.md entry 864).
  environmental=$(sed -n 's/^\([a-z0-9][a-z0-9 _-]*\): skipped unexpectedly (environment)[,:] *\(.*\)/\1 - \2/p' "$out" | sort -u | paste -sd'; ' -)
  if [ -n "$environmental" ]; then
    echo "==== SKIPPED (environment): $environmental" | tee -a "$GATE_LOG"
    skipped=$((skipped + 1))
    skipped_names="${skipped_names:+$skipped_names, }$(printf '%s' "$environmental" | sed 's/ - .*//')"
  fi
  unexpected=$(sed -n 's/^\([a-z0-9][a-z0-9 _-]*\): skipped unexpectedly[,:].*/\1/p' "$out" | sort -u | paste -sd', ' -)
  if [ -n "$unexpected" ]; then
    echo "==== FAILED (unexpected skip): $* - $unexpected" | tee -a "$GATE_LOG"
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }$unexpected (skipped unexpectedly)"
  fi
  # NOT RUN is a measurement the row did not make, printed by the row itself. It is not a skip - the row ran - and it is
  # not a pass for the thing it did not measure, so it is counted on its own line and named in the summary.
  local nr_rows nr_lines
  # Total over what rows print, and one line per name: a row can print NOT RUN lines under two different prefixes, and
  # joining them into one comma-separated string made one unreadable name out of two facts, which the merged sentence then
  # carried (docs/DECISIONS.md entry 897). The name is the text before the first colon with leading punctuation stripped, so a
  # row that says NOT RUN in a form this misses is a bug here and not in the row.
  local nr_name nr_lines
  while IFS= read -r nr_name; do
    [ -n "$nr_name" ] || continue
    nr_lines=$(grep -F "$nr_name" "$out" | grep -cF 'NOT RUN' || true)
    echo "==== NOT RUN (a measurement did not run): $nr_name - $nr_lines line(s)" | tee -a "$GATE_LOG"
    notrun=$((notrun + 1))
    notrun_lines=$((notrun_lines + nr_lines))
    notrun_names="${notrun_names:+$notrun_names, }$nr_name"
  done < <( { grep -F 'NOT RUN' "$out" || true; } | sed -E 's/^[^A-Za-z0-9]+//; s/:.*$//' | sed -E 's/[[:space:]]+$//' | awk '!seen[$0]++' )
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
  # The platform skip is a row too, so it asks the same question: a range that excludes it does not count it as skipped
  # on this host and as run on another.
  if ! next_row; then
    deferred=$((deferred + 1))
    return 0
  fi
  if [ "$count_only" = 1 ]; then
    rows=$((rows + 1))
    return 0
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
  # A skipped step is a row in the gate's order, so it carries its ordinal the same way a row that ran does. Without it a
  # host where these steps skip prints fewer ordinals than the gate has rows, and the shipment check refuses the log for a
  # reason that is not a defect in the log - a guard that blocks work for the wrong reason is a guard that gets disabled
  # (docs/DECISIONS.md entry 746).
  local header="==== $*"
  if [ "${GATE_ORDINALS:-0}" = 1 ]; then
    header="==== [${seen}/${gate_total_rows:-?}] $*"
  fi
  { echo "$header"; echo "$name: skipped, $reason - this step needs Linux"; } | tee -a "$GATE_LOG"
}

# The gate's last line: what did run, and what did not measure.
gate_summary() {
  # A chunk run says which range it covered, because a summary that reads like a whole pass while covering fifty rows is
  # the record this instrument exists to stop making (docs/DECISIONS.md entry 466).
  local chunk=""
  if [ -n "${GATE_ROWS:-}" ]; then
    if [ "$row_last_ran" -gt 0 ]; then
      chunk="chunk rows ${row_first}-${row_last_ran}, "
    else
      chunk="no row in ${row_first}-${row_last} ran, "
    fi
  fi
  # Into the log as well as to the console: the summary is what a chunk set is merged from, so a run whose summary exists
  # only in a terminal scrollback is a run nothing can add up (docs/DECISIONS.md entry 467).
  if [ "$failed" -ne 0 ]; then
    echo "gate: ${chunk}$rows rows, $skipped skipped, $failed failed: $failed_names" | tee -a "$GATE_LOG"
    return 1
  fi
  # A run whose rows printed NOT RUN did not measure everything it ran, so the sentence does not say every row passed:
  # it says no row failed and names the rows whose own output says a measurement did not happen. The older sentence is
  # kept for the case where every row measured, so a log that holds no NOT RUN line reads exactly as it did
  # (docs/DECISIONS.md entry 894).
  gate_sentence "$chunk" "$rows" "$skipped" "$skipped_names" "$notrun" "$notrun_lines" "$notrun_names" "" | tee -a "$GATE_LOG"
  return 0
}
