#!/usr/bin/env bash
# Is the shim DLL published to a path that outlives the run that built it (docs/DECISIONS.md entry 758).
#
# Why this row: `scripts/build-shim-dll.sh` links into a directory unique to its run and removes that directory on exit, and
# its contract is the path it prints on its last line. On a host that built the DLL successfully the trap deleted it before
# any of the four consumers could open it, and each failed on "which is not a file" - a build that reports success and an
# artefact nobody can read (docs/DECISIONS.md entries 754 and 758). The copy that fixes it cannot be exercised by building a
# PE image on this host, so this row drives the publish step itself, which is the step the build now ends with.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "shim publish row: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. A built DLL is published, the last line is the destination, and the file is there after the script has exited - which is
# the property the four consumers depend on and the one the trap broke.
printf 'MZ this is not a PE image, it is a file that has to survive\n' > "$work/built.dll"
rc=0
out=$(bash scripts/shim-publish.sh "$work/built.dll" "$work/published/shim.dll") || rc=$?
last=$(printf '%s\n' "$out" | tail -1)
if [ "$rc" -eq 0 ] && [ "$last" = "$work/published/shim.dll" ] && [ -f "$last" ] \
  && cmp -s "$work/built.dll" "$last"; then
  echo "shim publish row: a built DLL is copied to the destination, the last line is that path, and the file is still there after the script exits"
else
  fail "the published path is not the last line, or is not a file after the exit (exit $rc, last line '$last')"
fi

# 2. A destination that cannot be written is a failure, not a skip and not a printed path: a caller that took the last line
# would otherwise open something that does not exist, which is the state this row exists for.
rc=0
out=$(bash scripts/shim-publish.sh "$work/built.dll" /proc/shim-publish-cannot-exist/shim.dll 2>&1) || rc=$?
if [ "$rc" -ne 0 ] && [ "$(printf '%s\n' "$out" | tail -1)" != /proc/shim-publish-cannot-exist/shim.dll ]; then
  echo "shim publish row: a destination that cannot be written exits $rc and prints no path, so no caller can take one"
else
  fail "an unwritable destination exited $rc and printed '$(printf '%s\n' "$out" | tail -1)' as its last line"
fi

# 3. A build that produced nothing is the same shape: the script refuses rather than publishing a path to nothing.
rc=0
bash scripts/shim-publish.sh "$work/no-such-built.dll" "$work/published/other.dll" >/dev/null 2>&1 || rc=$?
if [ "$rc" -ne 0 ] && [ ! -e "$work/published/other.dll" ]; then
  echo "shim publish row: a built file that is not there exits $rc and publishes nothing"
else
  fail "a built file that is not there exited $rc and left $(if [ -e "$work/published/other.dll" ]; then echo a file; else echo no file; fi)"
fi

# 4. The build ends with the published path rather than the one inside the directory its trap removes. This is read from the
# script's text because the build cannot run here, and the check is proven below by making the substitution it looks for.
# The last matching line, taken by sed rather than by `tail -1`: a pipe into tail is the shape
# scripts/row-build-output-capture.sh refuses on sight, and it cannot tell a script's text from a build's output.
published_echo=$(sed -n 's/^echo "\$\(published\|dll\)"$/\1/p' scripts/build-shim-dll.sh | sed -n '$p')
if [ "$published_echo" = published ] && grep -q 'bash scripts/shim-publish.sh "\$dll"' scripts/build-shim-dll.sh; then
  echo "shim publish row: scripts/build-shim-dll.sh publishes the DLL and prints the published path, not the one under the directory its trap removes"
else
  fail "scripts/build-shim-dll.sh does not publish before printing: its last path echo is '${published_echo:-none}'"
fi
# The mutation: the check above is asked the same question about a copy that prints the pre-publish path, and it has to
# refuse it. A check that cannot fail for the reason it names is the defect this tree keeps meeting.
mutated=$work/build-shim-dll-mutated.sh
sed 's/^echo "\$published"$/echo "$dll"/' scripts/build-shim-dll.sh > "$mutated"
if [ "$(sed -n 's/^echo "\$\(published\|dll\)"$/\1/p' "$mutated" | sed -n '$p')" = dll ]; then
  echo "shim publish row: the same check refuses a copy that prints the path under the directory the trap removes, so it is not green because it matches nothing"
else
  fail "the mutation did not change the last path echo, so check 4 was not exercised"
fi

if [ "$failures" -ne 0 ]; then
  echo "shim publish row: $failures check(s) failed"
  exit 1
fi
echo "shim publish row: the artefact is copied out before the trap, the last line is a path that outlives the run, and a copy that fails is a failure rather than a skip"
