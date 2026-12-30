#!/usr/bin/env bash
# Merge the summaries of chunked gate runs into the one line an entry quotes.
#
# Why: a full pass outlasts the call limit where a bundle is cut, and a pass that cannot be run is not a check
# (docs/DECISIONS.md entry 466). The rows are run in chunks with `scripts/gate.sh --rows A:B`, each run's last line says
# which range it covered, and this adds those lines up. It is not a second opinion about whether the rows passed: it
# reports what the runs said, and it fails on a set that does not tile the rows exactly - a gap, an overlap, a repeated
# range, a log with no chunk line or a run that failed.
#
#   scripts/gate-merge.sh --expect 141 /tmp/gate-1.log /tmp/gate-2.log /tmp/gate-3.log
#
# The expected total is passed in by `scripts/gate.sh --merge`, which counts the rows in the script itself rather than
# trusting whoever cut the bundle to know how many there are.
set -euo pipefail
cd "$(dirname "$0")/.."
expect=""
if [ "${1:-}" = "--expect" ]; then
  expect=${2:-}
  shift 2
fi
if [ $# -lt 1 ]; then
  echo "gate-merge: usage: scripts/gate-merge.sh --expect N LOG..." >&2
  exit 2
fi
fail() {
  echo "gate-merge: $*"
  exit 1
}
# The pass sentence is written in one place, shared with the script that writes the chunk lines this script adds up:
# the merger refusing a form the gate emits is how the NOT RUN clause stopped a whole pass from being merged
# (docs/DECISIONS.md entry 894).
. "$(dirname "$0")/gate-sentence.sh"
total=0
skipped=0
failed=0
failed_names=""
skipped_names=""
notrun=0
notrun_lines=0
notrun_names=""
where=""
prev_end=0
declare -A seen_range=()
# Every chunk line in every log given, not just one per log: a log that holds a whole pass in chunks is as good an input as
# the per-chunk logs it was assembled from, and a reader should be able to hand in either (docs/DECISIONS.md entry 467).
for log in "$@"; do
  [ -f "$log" ] || fail "$log does not exist, so the rows it was meant to cover were not measured"
  count=$(grep -cE '^gate: chunk rows [0-9]+-[0-9]+, ' "$log" || true)
  [ "$count" -ge 1 ] || fail "$log holds no chunk summary line: it is not a chunk run of this gate"
  while IFS= read -r line; do
    if [[ "$line" =~ ^gate:\ chunk\ rows\ ([0-9]+)-([0-9]+),\ ([0-9]+)\ rows,\ ([0-9]+)\ skipped,\ ([0-9]+)\ failed:\ (.*)$ ]]; then
      a=${BASH_REMATCH[1]} b=${BASH_REMATCH[2]} rows=${BASH_REMATCH[3]} skip=${BASH_REMATCH[4]} bad=${BASH_REMATCH[5]}
      names=${BASH_REMATCH[6]}
      failed=$((failed + bad))
      failed_names="${failed_names:+$failed_names; }$names"
    elif [[ "$line" =~ ^gate:\ chunk\ rows\ ([0-9]+)-([0-9]+),\ no\ row\ failed\ \(([0-9]+)\ rows,\ ([0-9]+)\ skipped,\ ([0-9]+)\ row\(s\)\ printed\ ([0-9]+)\ NOT\ RUN\ line\(s\):\ (.*)\)$ ]]; then
      # The form the gate writes when a row printed NOT RUN: it is a pass with a gap named in it, so the gap is
      # carried up into the merged sentence rather than dropped (docs/DECISIONS.md entry 894).
      a=${BASH_REMATCH[1]} b=${BASH_REMATCH[2]} rows=${BASH_REMATCH[3]} skip=${BASH_REMATCH[4]}
      notrun=$((notrun + ${BASH_REMATCH[5]}))
      notrun_lines=$((notrun_lines + ${BASH_REMATCH[6]}))
      notrun_names="${notrun_names:+$notrun_names, }${BASH_REMATCH[7]}"
      names=""
    elif [[ "$line" =~ ^gate:\ chunk\ rows\ ([0-9]+)-([0-9]+),\ all\ rows\ passed\ \(([0-9]+)\ rows(,\ ([0-9]+)\ skipped(:\ (.*))?)?\)$ ]]; then
      a=${BASH_REMATCH[1]} b=${BASH_REMATCH[2]} rows=${BASH_REMATCH[3]} skip=${BASH_REMATCH[5]:-0}
      # The skipped names are the seventh group: a chunk with no skips says "0 skipped" and has no names at all, which is
      # the commonest line the gate writes (docs/DECISIONS.md entry 467).
      names=${BASH_REMATCH[7]:-}
    else
      fail "$log's chunk line is not a form this script can add up: $line"
    fi
    # A chunk's own count has to match its range. Ranges that tile and counts that sum can still be a lie: `rows 1-5` with
    # six rows and `rows 6-10` with four sum to ten on a ten-row gate and tile 1..10 (docs/DECISIONS.md entry 485).
    if [ "$rows" -ne $((b - a + 1)) ]; then
      fail "chunk $a-$b says it ran $rows row(s) and its range covers $((b - a + 1)): the count and the range disagree"
    fi
    # The same range measured twice must have measured the same thing; two runs that disagree are two records, and picking
    # one of them silently is how a red run becomes a green line.
    key="$a-$b"
    if [ -n "${seen_range[$key]:-}" ]; then
      [ "${seen_range[$key]}" = "$line" ] || fail "rows $a-$b are recorded twice with different results: '${seen_range[$key]}' and '$line'"
      continue
    fi
    seen_range[$key]=$line
    total=$((total + rows))
    skipped=$((skipped + skip))
    if [ -n "$names" ] && [ "$skip" -gt 0 ]; then
      rest=$names
      while [ -n "$rest" ]; do
        name=${rest%%,*}
        case "$rest" in
          *,*) rest=${rest#*,};;
          *) rest="";;
        esac
        name=$(printf '%s' "$name" | sed 's/^ *//; s/ *$//')
        [ -n "$name" ] || continue
        case ", $skipped_names," in
          *", $name,"*) ;;
          *) skipped_names="${skipped_names:+$skipped_names, }$name";;
        esac
      done
    fi
    where="${where:+$where, }$log rows $a-$b"
  done < <(grep -E '^gate: chunk rows [0-9]+-[0-9]+, ' "$log")
done
# The ranges have to tile 1..N with no gap and no overlap, whatever order the logs were handed in.
ordered=$(printf '%s\n' "${!seen_range[@]}" | sort -t- -k1,1n -k2,2n)
while IFS= read -r key; do
  a=${key%-*} b=${key#*-}
  [ "$a" -eq $((prev_end + 1)) ] || fail "the chunks cover rows up to $prev_end and then jump to row $a: the set has a gap or an overlap"
  prev_end=$b
done <<< "$ordered"
# The counts have to add up to the row count, and the message says which side is larger rather than printing a negative
# number: with the per-chunk count check above, a set whose counts match its ranges sums to its end, so this one check is
# also the end check, and an end check beside it could never fire (docs/DECISIONS.md entry 486).
if [ -n "$expect" ] && [ "$total" -ne "$expect" ]; then
  if [ "$total" -lt "$expect" ]; then
    fail "the chunks account for $total rows and this gate has $expect: $((expect - total)) row(s) were not measured by any chunk"
  else
    fail "the chunks account for $total rows and this gate has $expect: they measure $((total - expect)) row(s) more than the gate has"
  fi
fi
chunks=${#seen_range[@]}
if [ "$failed" -ne 0 ]; then
  echo "gate: $total rows, $skipped skipped, $failed failed: $failed_names, run in $chunks chunks: $where"
  exit 1
fi
summary=$(gate_sentence "" "$total" "$skipped" "$skipped_names" "$notrun" "$notrun_lines" "$notrun_names" ", run in $chunks chunks: $where")
# The merged log is kept under the tree its own markers name, so the record gate of a later cut reads the evidence this cut's
# entry cites instead of whatever is at the default path: one shared log means a cut's figures have a lifetime of one cut.
# The summary line goes into the copy as well, because a copy without it is a pass that did not finish, and the record gate
# refuses exactly that (docs/DECISIONS.md entry 878).
tree=$(grep -m1 '^pass: run ' "$1" 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="tree") print $(i+1)}' || true)
if [ -n "${tree:-}" ] && [ "$tree" != "unknown" ]; then
  cp "$1" "target/gate-${tree}.log"
  printf '%s\n' "$summary" >> "target/gate-${tree}.log"
  echo "gate: the merged log is kept at target/gate-${tree}.log, named by the tree it was cut at, with this summary line in it"
fi
printf '%s\n' "$summary"
