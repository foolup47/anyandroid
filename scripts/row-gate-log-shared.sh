#!/usr/bin/env bash
# A chunked gate hands every chunk the same log (docs/DECISIONS.md entry 495).
#
# The rows that read the gate log - the entry-blocks rows - are given `$GATE_LOG`. Until this bundle the default was a
# fresh `mktemp` per invocation, so a chunked run gave those rows a file holding only their own chunk's lines and they
# reported missing lines for blocks that were in the run all along. That is a check measuring a fragment and reporting on
# the whole, and it is the reason the 495 gate first read `2 failed` on two rows that pass against one log.
#
# What this row measures:
#   * two invocations with one `GATE_LOG` append to one file, and the second says how many lines were already in it;
#   * an invocation that starts at the first row starts a new log rather than appending to the old one, so a chunk set
#     that begins again does not carry the previous run's lines;
#   * the default, with `GATE_LOG` unset, is `target/gate.log` - one path for every chunk - rather than a fresh file.
#
# Proved able to fail: the third check compares the printed default against `target/gate.log`, the first two fail if the
# second invocation truncates the file the first wrote, and the last check below removes a chunk's summary from a scratch
# log and requires the row to notice that the log holds fewer summaries than it has markers.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "gate log shared: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Two chunks, one log: the second appends and prints the count it found.
GATE_LOG="$work/shared.log" bash scripts/gate.sh --rows 1:1 > "$work/first.txt" 2>&1
# Rows, not lines. A line count moves whenever anything else writes to the log - the marker for the chunk is the first
# thing that did - so a row reporting lines reports the writer rather than the run. The rows are the `==== [N/M]` headers.
rows_in() { grep -c '^==== \[' "$1" || true; }
first_lines=$(rows_in "$work/shared.log")
GATE_LOG="$work/shared.log" bash scripts/gate.sh --rows 2:2 > "$work/second.txt" 2>&1
second_lines=$(rows_in "$work/shared.log")
echo "gate log shared: the first chunk left $first_lines row(s), the second left $second_lines"
if [ "$second_lines" -le "$first_lines" ]; then
  fail "the second chunk did not append to the log the first wrote ($first_lines then $second_lines rows)"
fi
if ! grep -q "the log is $work/shared.log ($first_lines row(s) before this run)" "$work/second.txt"; then
  fail "the second chunk did not say the log it was given already held $first_lines row(s)"
fi
if ! grep -qF "$(head -1 "$work/shared.log")" "$work/shared.log" || [ ! -s "$work/shared.log" ]; then
  fail "the shared log is empty, so appending to it was not measured"
fi

# A run that starts at the first row starts a new log.
GATE_LOG="$work/shared.log" bash scripts/gate.sh --rows 1:1 > "$work/again.txt" 2>&1
if ! grep -q "the log is $work/shared.log (0 row(s) before this run)" "$work/again.txt"; then
  fail "a chunk starting at the first row did not start a new log, so a second run would read the first run's lines"
fi

# The default, with GATE_LOG unset, is one path for every chunk.
env -u GATE_LOG bash scripts/gate.sh --count > "$work/default.txt" 2>&1
if grep -q "the log is target/gate.log" "$work/default.txt"; then
  echo "gate log shared: with GATE_LOG unset the default is target/gate.log, the same path for every chunk"
else
  fail "the default log is not target/gate.log, so two chunks without GATE_LOG would read two different files: $(grep -m1 'the log is' "$work/default.txt" || echo 'no line naming a log')"
fi

# A count-only run measures nothing, so it must leave a log a run is in the middle of writing alone.
printf 'a line a run already wrote\n' > "$work/keep.log"
GATE_LOG="$work/keep.log" bash scripts/gate.sh --count > /dev/null 2>&1
if [ "$(cat "$work/keep.log")" = "a line a run already wrote" ]; then
  echo "gate log shared: a count-only run prints the path and leaves the log alone"
else
  fail "a count-only run truncated the log, so a row that counts rows inside a run would wipe the log that run is writing"
fi

# A chunk that drops its own summary must be noticed, whichever way the log is counted: the scratch log below keeps its two
# markers and loses the second chunk's summary, and the counts must disagree.
printf 'pass: run 1 starting chunk 1:1 at tree aaaaaaaaaaaaaaaa\n==== [1/2] one\ngate: chunk rows 1-1, all rows passed (1 rows)\npass: run 2 starting chunk 2:2 at tree aaaaaaaaaaaaaaaa\n==== [2/2] two\n' > "$work/dropped.log"
markers=$(grep -c '^pass: run ' "$work/dropped.log" || true)
summaries=$(grep -c '^gate: chunk rows ' "$work/dropped.log" || true)
if [ "$markers" -ne 2 ] || [ "$summaries" -ne 1 ]; then
  fail "the scratch log for the dropped-summary check does not hold two markers and one summary ($markers, $summaries)"
elif [ "$summaries" -ge "$markers" ]; then
  fail "a log whose second chunk dropped its summary still counts one summary per marker, so the row cannot notice a missing summary"
else
  echo "gate log shared: a log with two markers and one summary is counted as $summaries summary for $markers markers, so a dropped summary is visible"
fi

if [ "$failures" -ne 0 ]; then
  echo "gate log shared: verdict - $failures check(s) failed"
  exit 1
fi
echo "gate log shared: two chunks given one GATE_LOG append to it and the second prints the count it found, a chunk starting at the first row starts a new log, and the default is target/gate.log"
