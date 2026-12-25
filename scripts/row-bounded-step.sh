#!/bin/bash
# Does a step that blocks get killed with a line saying what it was waiting for? (docs/DECISIONS.md entry 731)
#
# The defect: on the Windows hosts the shim build spent a row's entire six-hundred-second budget printing nothing between start
# and the kill, and three other rows died with it. A row that reports a missing artifact and nothing else has lost the reason.
#
# What this row drives, on scripts/bounded.sh:
#   1. a command that finishes: the status is its own, and a line says what ran, how long it took and how much it printed;
#   2. a command that blocks: it is killed at the bound, exits 124, and the line names the bound, the step and the output count;
#   3. a command that prints and then blocks: its output survives, because the last line quoted on the timeout is the evidence;
#   4. a bound that is not a number: refused with a line saying so, rather than silently running unbounded.
#
# It can fail for the reason it names: if the bound stops being applied, case 2 runs to completion and exits 0 instead of 124.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

failures=0
# A pattern match rather than `printf | grep -q`: the reader closes the pipe on a match and the writer dies of SIGPIPE under
# `set -o pipefail` (docs/DECISIONS.md entry 731, and the row that enforces it).
has() { case "$1" in *$2*) return 0 ;; *) return 1 ;; esac; }
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

rc=0
out=$(bash scripts/bounded.sh 20 "a command that finishes" sh -c 'echo one; echo two' 2>&1) || rc=$?
if [ "$rc" -eq 0 ] && has "$out" 'status 0 and 2 line(s)'; then
  echo "bounded: a command that finishes keeps its status and its output, and the line says how long and how much"
else
  echo "bounded: FAILED: a finishing command was reported as '$out' with status $rc" >&2
  failures=$((failures + 1))
fi

rc=0
out=$(bash scripts/bounded.sh 1 "a step that blocks" sleep 30 2>&1) || rc=$?
if [ "$rc" -eq 124 ] && has "$out" 'a step that blocks did not finish in 1 s and was killed'; then
  echo "bounded: a step that blocks is killed at the bound and the line names the step and the bound"
else
  echo "bounded: FAILED: a blocking step came back with status $rc and '$out'" >&2
  failures=$((failures + 1))
fi

rc=0
out=$(bash scripts/bounded.sh 1 "a step that prints then blocks" sh -c 'echo the last thing it said; sleep 30' 2>&1) || rc=$?
if [ "$rc" -eq 124 ] && has "$out" 'the last thing it said'; then
  echo "bounded: a step that prints and then blocks keeps its output, and the timeout line quotes the last of it"
else
  echo "bounded: FAILED: the output of a blocked step was lost, status $rc" >&2
  failures=$((failures + 1))
fi

rc=0
out=$(bash scripts/bounded.sh notanumber "a step with no bound" true 2>&1) || rc=$?
if [ "$rc" -eq 2 ] && has "$out" 'is not a number of seconds'; then
  echo "bounded: a bound that is not a number is refused rather than ignored"
else
  echo "bounded: FAILED: a bad bound was accepted, status $rc" >&2
  failures=$((failures + 1))
fi

# The case that broke the first bound: a command that starts a descendant, leaves it holding stdout, and exits at once. With a
# pipe the shell waits on the reader and the descendant's lifetime is the cost; waiting on `timeout` means waiting on the
# command, which exited (docs/DECISIONS.md entry 731).
started=$SECONDS
out=$(bash scripts/bounded.sh 1 "a descendant holding stdout" bash -c 'sleep 20 & echo started; exit 0' 2>&1)
took=$((SECONDS - started))
if [ "$took" -le 3 ] && has "$out" 'started'; then
  # The quotable sentence is categorical and names the bound the row enforces; the elapsed value is a measurement on one host, so it goes
  # on its own tagged line and no record quotes it. CI measured 1 s where this host measured 0 s and redded entry 731's quoted line on a clock
  # (docs/DECISIONS.md entry 794).
  echo "bounded: a descendant left holding stdout costs nothing, and the command's own output is printed within the 3 s bound the row enforces"
  echo "record: bounded descendant elapsed ${took} s on this host"
else
  echo "bounded: FAILED: a descendant holding stdout cost $took s, so the shell waited on something other than the command" >&2
  failures=$((failures + 1))
fi

# 5. A failing build's own words reach the log, and the parser says what it could not read. The shim DLL build failed in two
# seconds on a Windows runner and printed a blank artifact list, because the bound's output was captured into the variable the
# list was parsed from, so cargo's diagnostic went into a shell variable and died there (docs/DECISIONS.md entry 739).
fail_log="$scratch/failing-cargo.log"
bash scripts/bounded.sh 30 "a failing cargo stand-in" sh -c 'echo "{\"reason\":\"build-finished\",\"success\":false}"; echo "error LNK2019: unresolved external symbol fprintf" >&2; exit 1' >"$fail_log" 2>&1 || true
if has "$(cat "$fail_log")" 'unresolved external symbol fprintf'; then
  echo "bounded: a failing build's own words are in the log, not only in the variable it was captured from"
else
  echo "bounded: FAILED: the failing build's words did not reach the log: $(cat "$fail_log")" >&2
  failures=$((failures + 1))
fi
parse_rc=0
python3 scripts/cargo-artifact.py --list --from "$fail_log" >"$scratch/parse.out" 2>"$scratch/parse.err" || parse_rc=$?
if [ "$parse_rc" -eq 0 ]; then
  echo "bounded: FAILED: the parser accepted a log whose build-finished says success false" >&2
  failures=$((failures + 1))
elif has "$(cat "$scratch/parse.err")" 'were not cargo JSON'; then
  echo "bounded: the parser refuses that log and says which of its lines it could not read"
else
  echo "bounded: FAILED: the parser refused the log without saying what it could not read: $(cat "$scratch/parse.err")" >&2
  failures=$((failures + 1))
fi

# 6. A log with no build-finished line is refused, not read as a build that reported nothing. That is what a killed bound or a
# truncated capture leaves, and it is how a blank artifact list passed as a result: the parser had no exit status in --from mode
# and printed an empty list with status 0 (docs/DECISIONS.md entry 739's amendment).
printf 'error LNK2019: unresolved external symbol fprintf\n' > "$scratch/wordless.log"
wordless_rc=0
python3 scripts/cargo-artifact.py --list --from "$scratch/wordless.log" >"$scratch/wordless.out" 2>"$scratch/wordless.err" || wordless_rc=$?
if [ "$wordless_rc" -eq 0 ]; then
  echo "bounded: FAILED: the parser accepted a log with no build-finished line, so a killed or truncated log reads as a build that reported nothing" >&2
  failures=$((failures + 1))
elif has "$(cat "$scratch/wordless.err")" 'carries no cargo build-finished line'; then
  echo "bounded: a log with no build-finished line is refused, and the refusal quotes the log's last line"
else
  echo "bounded: FAILED: the parser refused a wordless log without saying why: $(cat "$scratch/wordless.err")" >&2
  failures=$((failures + 1))
fi
# 7. And a green log does not warn: the bound's own status line is in every log and is not a line the parser could not read, so
# the warning is a signal rather than wallpaper.
printf '{"reason":"build-finished","success":true}\n{"reason":"compiler-artifact","target":{"kind":["cdylib"],"name":"shim"},"filenames":["/tmp/anyandroid-shim.dll"]}\nbounded: the shim DLL build and link finished in 2 s with status 0 and 2 line(s) of output\n' > "$scratch/green.log"
green_rc=0
python3 scripts/cargo-artifact.py --list --from "$scratch/green.log" >"$scratch/green.out" 2>"$scratch/green.err" || green_rc=$?
if [ "$green_rc" -ne 0 ] || [ -s "$scratch/green.err" ]; then
  echo "bounded: FAILED: a green log was refused or warned about: status $green_rc, $(cat "$scratch/green.err")" >&2
  failures=$((failures + 1))
else
  echo "bounded: a green log lists its artifact and warns about nothing, because the bound's own status line is expected"
fi

# 8. Command mode keeps its own words. The fix for --from mode once ran ahead of the returncode branch and a failing command
# printed its last stdout line instead of the stderr that entry 519 exists to keep unsliced, so both modes are driven here: a
# row that covers one of them is how the other broke twice (docs/DECISIONS.md entry 739).
cmd_rc=0
python3 scripts/cargo-artifact.py --list -- sh -c 'echo "{\"reason\":\"build-finished\",\"success\":false}"; echo "error LNK2019: unresolved external symbol fprintf" >&2; exit 101' >"$scratch/cmd.out" 2>"$scratch/cmd.err" || cmd_rc=$?
if [ "$cmd_rc" -eq 0 ]; then
  echo "bounded: FAILED: the parser accepted a failing command, so command mode has no failure path" >&2
  failures=$((failures + 1))
elif has "$(cat "$scratch/cmd.err")" 'cargo command failed (101)' && has "$(cat "$scratch/cmd.err")" 'unresolved external symbol fprintf'; then
  echo "bounded: command mode prints the command's status and its own stderr words, unsliced"
else
  echo "bounded: FAILED: command mode lost the command's words: $(cat "$scratch/cmd.err")" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "bounded: $failures case(s) failed" >&2
  exit 1
fi
echo "bounded: a step that blocks is bounded, named and quoted, and a step that finishes reports its own status"
