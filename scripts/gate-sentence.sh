#!/usr/bin/env bash
# One place that writes the gate's pass sentence, because two scripts write it and a third will read it
# (docs/DECISIONS.md entry 894).
#
# scripts/gate-step.sh writes one line per chunk and scripts/gate-merge.sh writes the line a whole pass ends with. When the
# NOT RUN clause was added to the first and not the second, the merger refused the chunk line and the pass could not be
# added up at all. So the sentence lives here: both scripts source this file and neither holds its own copy, and the record
# gate learns the same sentence in one place when it is taught to read it (docs/DECISIONS.md entry 895).
#
# usage: gate_sentence <prefix> <rows> <skipped> <skipped_names> <notrun_rows> <notrun_lines> <notrun_names> <suffix>
gate_sentence() {
  local prefix=$1 rows=$2 skipped=$3 skipped_names=$4 notrun=$5 notrun_lines=$6 notrun_names=$7 suffix=$8
  if [ "$notrun" -gt 0 ]; then
    printf 'gate: %sno row failed (%s rows, %s skipped, %s row(s) printed %s NOT RUN line(s): %s)%s\n' \
      "$prefix" "$rows" "$skipped" "$notrun" "$notrun_lines" "$notrun_names" "$suffix"
  elif [ "$skipped" -eq 0 ]; then
    printf 'gate: %sall rows passed (%s rows, 0 skipped)%s\n' "$prefix" "$rows" "$suffix"
  else
    printf 'gate: %sall rows passed (%s rows, %s skipped: %s)%s\n' "$prefix" "$rows" "$skipped" "$skipped_names" "$suffix"
  fi
}
