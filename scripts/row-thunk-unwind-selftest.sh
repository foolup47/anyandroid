#!/bin/bash
# Does the unwind row tell the truth about itself?
#
# Why it exists: the row shipped a version that printed "every check passed" before any check had run, on every run
# including red ones, and nothing in the gate could see it because the row still exited correctly. A row that asserts a
# verdict it has not reached is worse than one that hides a diagnostic. This runs the row twice - once as it stands, once
# with a named check forced to fail - and asserts what the output says about itself (docs/DECISIONS.md entry 419).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
pass_line="thunk unwind: every check passed"
frontier="thunk unwind: frontier on"
run_once() {
  local label=$1 output rc
  shift
  output=$(env "$@" bash scripts/row-thunk-unwind.sh 2>&1)
  rc=$?
  printf '%s\n' "$output" > "target/thunk/selftest-$label.log"
  printf '%s\n' "$output"
  return $rc
}
echo "thunk unwind selftest: running the row as it stands"
if ! green=$(run_once green THUNK_FORCE_FAIL=); then
  echo "thunk unwind selftest: the row failed with no check forced, so this selftest cannot judge its reporting"
  exit 1
fi
printf '%s\n' "$green" | sed 's/^/  green: /'
green_count=$(grep -cF "$pass_line" <<<"$green")
if [ "$green_count" -ne 1 ]; then
  echo "thunk unwind selftest: the pass line appears $green_count time(s) in a green run, and it must appear exactly once"
  exit 1
fi
first=$(head -1 <<<"$green")
if [ "$first" = "$pass_line" ]; then
  echo "thunk unwind selftest: the pass line is the first line of the output, so it was printed before any check ran"
  exit 1
fi
if ! grep -qF "$frontier" <<<"$green"; then
  echo "thunk unwind selftest: a green run printed no frontier line"
  exit 1
fi
# The not-run accounting is asserted where the skip applies, and the assertion is the thing that fails: a row that
# reclassified a skipped check as one that ran would change the counts and this check would exit 1
# (docs/DECISIONS.md entry 421). The total is ten checks; on a host where the dynamically linked guest does not load one of
# them is not run, and on a host where it does load all ten run.
verdict=$(grep -E '^thunk unwind: verdict - ' <<<"$green" | tail -1)
ran=$(sed -n 's/.*verdict - \([0-9]*\) check(s) ran.*/\1/p' <<<"$verdict")
not_run=$(sed -n 's/.* \([0-9]*\) not run.*/\1/p' <<<"$verdict")
failed=$(sed -n 's/.* \([0-9]*\) failed.*/\1/p' <<<"$verdict")
if [ -z "$ran" ] || [ -z "$not_run" ] || [ -z "$failed" ]; then
  echo "thunk unwind selftest: the verdict line could not be read, so the not-run accounting is not asserted"
  exit 1
fi
if grep -qF 'the dynamically linked guest does not load' <<<"$green"; then
  if [ "$not_run" -ne 1 ]; then
    echo "thunk unwind selftest: the dynamic guest does not load here and the verdict reports $not_run not run, where this row skips exactly one check"
    exit 1
  fi
  if [ "$ran" -ne 9 ]; then
    echo "thunk unwind selftest: the dynamic guest does not load here and the verdict reports $ran checks ran, where nine of the ten are reached"
    exit 1
  fi
  echo "thunk unwind selftest: the dynamic guest does not load here, and the verdict reports 9 ran, $failed failed, 1 not run - the skipped check is not counted among those that ran"
else
  echo "thunk unwind selftest: not asserted - the dynamic guest loads on this host, so nothing is skipped and the not-run count is 0 by construction ($ran ran, $failed failed, $not_run not run)"
fi
echo "thunk unwind selftest: a green run prints the pass line once, not first, and carries a frontier line"
echo "thunk unwind selftest: running the row with the catch check forced to fail"
red=$(run_once red THUNK_FORCE_FAIL=catch) && red_rc=0 || red_rc=$?
printf '%s\n' "$red" | sed 's/^/  red: /'
if [ "$red_rc" -eq 0 ]; then
  echo "thunk unwind selftest: the row exited 0 with a check forced to fail, so it cannot report a failure at all"
  exit 1
fi
if [ "$red_rc" -ne 1 ]; then
  echo "thunk unwind selftest: the row exited $red_rc with a check forced to fail, and 1 is the status a failed check gives"
  exit 1
fi
if ! grep -qF 'failed: the guest'"'"'s own catch, forced to fail by THUNK_FORCE_FAIL' <<<"$red"; then
  echo "thunk unwind selftest: the verdict does not name the check that was forced to fail"
  exit 1
fi
if ! grep -qF "$frontier" <<<"$red"; then
  echo "thunk unwind selftest: a red run printed no frontier line"
  exit 1
fi
if grep -qF "$pass_line" <<<"$red"; then
  echo "thunk unwind selftest: a red run printed the pass line"
  exit 1
fi
echo "thunk unwind selftest: a red run exits 1, names the check that failed, prints the frontier line and never prints the pass line"
# The trap's own guarantee: a run that ends early, before any verdict, still prints its frontier line, and the line can
# only have come from the EXIT trap because the row no longer calls print_frontier itself
# (docs/DECISIONS.md entry 420).
echo "thunk unwind selftest: running the row so that it ends early, before any verdict"
early=$(run_once early THUNK_DIE_AFTER=1) && early_rc=0 || early_rc=$?
printf '%s\n' "$early" | sed 's/^/  early: /'
if [ "$early_rc" -ne 3 ]; then
  echo "thunk unwind selftest: the row ended early with status $early_rc, and 3 is the status it gives itself"
  exit 1
fi
if ! grep -qF "$frontier" <<<"$early"; then
  echo "thunk unwind selftest: a run that ended early printed no frontier line, so the EXIT trap is not what prints it"
  exit 1
fi
if grep -qF "thunk unwind: verdict" <<<"$early"; then
  echo "thunk unwind selftest: a run that ended early printed a verdict"
  exit 1
fi
if grep -qF "$pass_line" <<<"$early"; then
  echo "thunk unwind selftest: a run that ended early printed the pass line"
  exit 1
fi
echo "thunk unwind selftest: a run that ends early exits 3, prints its frontier line from the trap and prints no verdict"
