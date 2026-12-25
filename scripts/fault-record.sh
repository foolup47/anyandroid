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
  echo "fault record: $path (from $where), $(wc -c <"$path" | tr -d ' ') byte(s), first line: $(head -1 "$path")"
else
  echo "fault record: expected at $path (from $where) and there is no file, so the run that died left no record"
fi
