#!/bin/bash
# The frontier: the first JNI entry the pinned guest object reaches that this environment does not answer.
#
# The file `fixtures/jni/guest-frontier.txt` holds it as "<index> <reason> <heap>". This row runs the probe and refuses
# a frontier that is not the one recorded, so implementing an entry cannot silently move the frontier: the commit that
# moves it updates the file, and that diff is the record of progress (docs/DECISIONS.md entry 376).
#
# The completed state carries the version `JNI_OnLoad` answered - `none - completed <heap> JNI_OnLoad=0x10006` - and a
# negative return is refused by the probe before this row sees a line, so `-1` can never be recorded as completion
# (docs/DECISIONS.md entry 386).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
out=$(bash scripts/probe-jni-guest-environment.sh 2>&1)
printf '%s\n' "$out" | grep -E 'jni trace|probe jni guest environment' || true
reached=$(printf '%s\n' "$out" | sed -n 's/.*first call through this environment is entry \([0-9]*\) \(.*\), stopped because \(.*\) against \(.*\)$/\1 \2 \3 \4/p' | head -1)
if [ -z "$reached" ]; then
  reached=$(printf '%s\n' "$out" | grep -E '^none - completed [^ ]+ JNI_OnLoad=0x[0-9a-f]+$' | head -1)
fi
if [ -z "$reached" ]; then
  echo "shim jni guest frontier: the probe did not report a frontier, so nothing was compared"
  exit 1
fi
recorded=$(head -1 fixtures/jni/guest-frontier.txt | sed 's/[[:space:]]*$//')
if [ "$reached" != "$recorded" ]; then
  echo "shim jni guest frontier: the guest now stops at '$reached' and fixtures/jni/guest-frontier.txt records '$recorded'"
  exit 1
fi
echo "shim jni guest frontier: the guest's first unanswered entry is '$recorded', as recorded"
