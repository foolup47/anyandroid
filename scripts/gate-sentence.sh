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

# The reader's side of the same sentence, in the same file as the writer's. A log whose summary is a pass carries either the
# form written when every row measured or the form written when a row printed NOT RUN; a reader that knows only the first
# refuses a log the gate is now producing on every host with a missing tool (docs/DECISIONS.md entry 895).
gate_sentence_is_pass() {  # <file>
  # The last line the gate wrote about its own pass, and whether it says pass. A log whose last word is a failure is not a
  # pass even when an earlier line in it was one, which is the shape a truncated or merged-wrong log arrives in.
  local file=$1 last
  last=$(grep -E '^gate: ' "$file" | tail -1)
  case "$last" in
    "gate: all rows passed ("*|"gate: no row failed ("*) return 0 ;;
    "gate: chunk rows "*" all rows passed ("*|"gate: chunk rows "*" no row failed ("*) return 0 ;;
  esac
  return 1
}

# A CI job log prefixes every line with an ISO timestamp, so a reader that expects the gate's own lines at the start of a
# line sees an empty log. Rows that take a CI log as input need this, and it lives beside the sentence because both are the
# same question: what does a pass look like once it has been through a job (docs/DECISIONS.md entry 895).
gate_log_strip_ci_prefix() {  # <in> <out>
  sed -E 's/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z ?//' "$1" > "$2"
}
