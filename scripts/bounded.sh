#!/bin/bash
# Run a command with a time bound, and say what it was waiting for when the bound is what ended it (docs/DECISIONS.md entry 731).
#
# Why this exists: on the Windows hosts the shim build spent a row's entire six-hundred-second budget printing nothing between
# start and the kill, and took three other rows with it. A step that can block with no output is worth a bound even if it never
# blocks again, because the value is not the kill - it is the line that says how long it waited, what for, and what the command
# had printed by then. Without it the row reports a missing artifact and the reason is gone.
#
#   scripts/bounded.sh 300 "the shim DLL link" cargo rustc -q -p anyandroid-shim -- ...
#
# The command's output is streamed to stdout as it arrives and kept in a temp file so the last lines can be quoted on a timeout.
# Exit status is the command's own, or 124 when the bound ended it, which is the status `timeout` uses.
set -Eeuo pipefail
if [ "$#" -lt 3 ]; then
  echo "bounded: usage: scripts/bounded.sh <seconds> <what it is waiting for> <command> [args...]" >&2
  exit 2
fi
bound="$1"
what="$2"
shift 2
case "$bound" in
  ''|*[!0-9]*)
    echo "bounded: '$bound' is not a number of seconds, so there is no bound to apply to $what" >&2
    exit 2
    ;;
esac
out=$(mktemp)
trap 'rm -f "$out"' EXIT
started=$(date +%s)
rc=0
# The command's output goes to a file and the file is printed after `timeout` returns, and that is the whole point: with a
# pipe, `timeout cmd | tee file`, the shell waits on `tee`, which waits on the pipe, which any descendant of the command holds
# open after the command itself has exited - so a command that starts a background child and returns at once still costs the
# descendant's lifetime, and the bound never fires because the direct child did exit
# (docs/DECISIONS.md entry 731). Waiting on `timeout` is waiting on the command.
timeout "$bound" "$@" > "$out" 2>&1 || rc=$?
cat "$out"
elapsed=$(( $(date +%s) - started ))
lines=$(awk 'END { print NR }' "$out")
if [ "$rc" -eq 124 ]; then
  echo "bounded: $what did not finish in $bound s and was killed; it printed $lines line(s) in that time and its last line was:"
  tail -1 "$out"
  exit 124
fi
echo "bounded: $what finished in $elapsed s with status $rc and $lines line(s) of output"
exit "$rc"
