#!/bin/bash
# Where did the shim's fault handler write its record, and what is in it?
#
# The defect: on Windows the handler printed `nowhere: ANYANDROID_FAULT_LOG is unset, so the handler prints nothing`, so six dying
# rows produced no record of the access, the module or the offset - and the offset at 0xfbe00 is the one number the B1 work turns on
# (docs/DECISIONS.md entry 793). A row that dies now says where its record is, or that there is none and why.
set -u
path=${ANYANDROID_FAULT_LOG:-}
# Which workflow the variable was found in: GitHub sets GITHUB_WORKFLOW to the workflow's name, so a Windows death names the workflow
# whose env block supplied the path instead of leaving a reader to guess whether the variable reached that job at all
# (docs/DECISIONS.md entry 794).
where=${GITHUB_WORKFLOW:-a local run, no workflow}
if [ -z "$path" ]; then
  echo "fault record: none - ANYANDROID_FAULT_LOG is unset in $where, so the handler printed nothing and this death left no record"
  exit 0
fi
if [ -f "$path" ]; then
  # What the file holds, and how much of it this line is showing. The line used to print `first line` and nothing else, so a file
  # carrying several deaths read as one, and before 815 a file shared by the whole job read as this row's. Both are the same
  # defect: a line that says more than the file it read (docs/DECISIONS.md entry 815).
  bytes=$(wc -c <"$path" | tr -d ' ')
  records=$(grep -c . "$path" || true)
  if [ "$bytes" = 0 ]; then
    echo "fault record: $path (from $where) is empty, so the handler wrote no record for this row"
  elif [ "$records" = 1 ]; then
    echo "fault record: $path (from $where), $bytes byte(s), one line: $(head -1 "$path")"
  else
    echo "fault record: $path (from $where), $bytes byte(s), $records line(s), and this is the first of them: $(head -1 "$path")"
    # The whole record, not its first line: a fault writes three lines - where, the stack, the registers - and one fault with
    # several lines is three lines, so a summary that shows only the first cannot say whether a file holding nine lines is
    # three faults or one (docs/DECISIONS.md entry 819). The lines below carry their own `line N of at most 24` marker, so the
    # summary and the body do not repeat a claim about which is which.
    sed 's/^/  /' "$path"
  fi
else
  echo "fault record: expected at $path (from $where) and there is no file, so the run that died left no record"
fi
