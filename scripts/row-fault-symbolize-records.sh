#!/bin/bash
# What the crash rows' own records say, resolved to functions.
#
# The four rows that die on the runner - translate-bench, p0-ceiling, luanti-value-host, p0-control-stops - each get their own
# fault record, named after the row and removed before the row runs (scripts/gate-step.sh). This reads those four records,
# resolves every module offset in them against the artifacts the same build left behind, and states what it read: the file, the
# frames, and the functions. Four outcomes, and they are four different facts:
#   the crash row did not run on this host            - said, and not counted as a pass or a failure
#   the crash row ran and left no record              - a red: the instrument wrote nothing
#   the record is there and empty                     - a red, the same fact one step further on
#   the record holds frames but none of them resolves - a red: the modules are not here, or the offsets are not code
# A row that passes on zero frames resolved is green on nothing, which is what this project spent a night removing
# (docs/DECISIONS.md entry 882).
set -Eu
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
failures=0
# The disassembler and nm this host carries are the tree's own llvm build, and its tools need their libraries on the path.
export LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-$HOME/llvm/usr/lib/x86_64-linux-gnu}"
fault_root=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
gate_log=${GATE_LOG:-target/gate.log}

# The record's path, computed the way scripts/gate-step.sh computes it: the row's command line, every character that is not a
# letter, digit, dot, underscore or dash replaced, so one row's record cannot be another's.
record_for() {
  local name
  name=$(printf '%s' "$1" | tr -c 'a-zA-Z0-9._-' '-' | sed 's/-\+$//')
  printf '%s/fault-%s.log' "$fault_root" "$name"
}

# A crash row that did not run on this host has no record and no verdict to give: the Windows-only rows are skipped on Linux,
# and a skipped row is not a row that passed (docs/DECISIONS.md entry 882).
ran_here() {
  [ -f "$gate_log" ] && grep -q "^==== \[[0-9]*/[0-9]*\] $1$" "$gate_log"
}

# A record is written by the Windows exception handler. A host without one cannot produce a record whatever its rows do, and
# saying that is not the same as passing: it is the fact that this row measured nothing here (docs/DECISIONS.md entry 882).
case "$(uname -s 2>/dev/null || echo unknown)" in
  MINGW*|MSYS*|CYGWIN*|Windows_NT) windows_host=1 ;;
  *) windows_host=0 ;;
esac
if [ "$windows_host" -eq 0 ]; then
  # A skip, not a pass with a line saying it measured nothing: the gate summary is the line a reader actually reads, and a row
  # that measured nothing has to appear in it as a skip rather than inside a count of passes (docs/DECISIONS.md entry 884).
  echo "fault symbolize records: skipped, this host is $(uname -s 2>/dev/null || echo unknown) and has no Windows exception handler, so the crash rows leave no record here"
  exit 0
fi

skipped_here=0
read_here=0
for row in "bash scripts/row-arm64-translate-bench.sh" "bash scripts/row-p0-ceiling.sh" "bash scripts/row-luanti-value-host.sh" "bash scripts/row-p0-control-stops.sh"; do
  record=$(record_for "$row")
  if ! ran_here "$row"; then
    echo "fault symbolize records: $row did not run on this host, so its record was not read and this row does not call that a pass"
    skipped_here=$((skipped_here + 1))
    continue
  fi
  if [ ! -f "$record" ]; then
    echo "fault symbolize records: FAILED: $row ran on this host and left no record at $record, so the handler wrote nothing" >&2
    failures=$((failures + 1))
    continue
  fi
  if [ ! -s "$record" ]; then
    echo "fault symbolize records: FAILED: $row ran and its record at $record is empty, so the handler wrote nothing" >&2
    failures=$((failures + 1))
    continue
  fi
  read_here=$((read_here + 1))
  echo "fault symbolize records: reading $record for $row ($(wc -c < "$record" | tr -d ' ') byte(s), $(grep -c 'in ' "$record" || true) frame line(s))"
  # The modules are resolved from the artifacts this build left: the shim and the translator are this tree's own, and a module
  # that is not here is reported unresolved rather than dropped.
  table=()
  for candidate in anyandroid_shim p0_translate; do
    image=$(find target -maxdepth 4 -name "$candidate*.dll" -o -maxdepth 4 -name "$candidate*.exe" -o -maxdepth 4 -name "lib$candidate*.so" 2>/dev/null | head -1)
    [ -n "$image" ] && table+=("$candidate=$image")
  done
  out=$(python3 scripts/fault-symbolize.py "$record" "${table[@]}" 2>&1)
  printf '%s\n' "$out"
  resolved=$(printf '%s\n' "$out" | sed -n 's/^symbolize: \([0-9]*\) resolved.*/\1/p')
  if [ "${resolved:-0}" -eq 0 ]; then
    echo "fault symbolize records: FAILED: $record holds frames and none of them resolved, so this row has nothing to report about the fault" >&2
    failures=$((failures + 1))
  fi
done

echo "fault symbolize records: $read_here record(s) read and $skipped_here row(s) not run on this host"
if [ "$failures" -ne 0 ]; then
  echo "fault symbolize records: $failures failure(s)"
  exit 1
fi
if [ "$read_here" -eq 0 ]; then
  echo "fault symbolize records: no crash row ran on this host, so this row measured nothing and says so rather than passing on zero records"
  exit 0
fi
echo "fault symbolize records: every crash row that ran on this host left a record, every record held frames, and every record's frames were resolved against this build's artifacts"
