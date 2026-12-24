#!/bin/bash
# No row may discard a build's reason, in shell or in a helper (docs/DECISIONS.md entry 745).
#
# build-shim.sh and build-shim-dll.sh report their terminal failures on stdout, so a row that sends a build to /dev/null, or
# through a pipe that keeps only the last line, reds - or skips - with the reason gone. That cost a Windows run, and it was in
# thirteen shell rows and two Python helpers at once. This row refuses the shape, so the sixteenth cannot land.
#
# One matcher, used twice: the same `refuse_line` runs over the tree and over a scratch file holding both shapes. A second
# looser matcher for the self-proof is what let a broken scan stay green, and that is the defect this row exists to refuse
# (docs/DECISIONS.md entry 745).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
offenders=0

# The matcher. A line that names a build script and ends it in /dev/null, or pipes it into tail -1, is refused. Comment
# lines are skipped by their own leading #, which is what a comment filter has to test.
refuse_line() { # file, line
  local file=$1 line=$2 trimmed
  trimmed="${line#"${line%%[![:space:]]*}"}"
  case "$trimmed" in '#'*) return 0 ;; esac
  case "$line" in
    *build-shim.sh*'| tail -1'*|*build-shim-dll.sh*'| tail -1'*)
      echo "build output capture: FAILED: $file pipes a build into tail -1, which keeps the last line and drops the rest: $line" >&2
      return 1 ;;
    *build-shim.sh*'/dev/null'*|*build-shim-dll.sh*'/dev/null'*)
      echo "build output capture: FAILED: $file sends a build's output to /dev/null, so a failure there loses its reason: $line" >&2
      return 1 ;;
    *build-shim.sh*'DEVNULL'*|*build-shim-dll.sh*'DEVNULL'*)
      echo "build output capture: FAILED: $file sends a build's output to DEVNULL, so a failure there loses its reason: $line" >&2
      return 1 ;;
  esac
  return 0
}

# The tree: every shell row and every Python helper, because a scan of the shell files is a scan of the convenient files.
for file in scripts/row-*.sh scripts/*.py; do
  # This row holds the refused shapes on purpose, in a scratch file, so it is not its own offender.
  [ "$file" = "scripts/row-build-output-capture.sh" ] && continue
  while IFS= read -r line; do
    refuse_line "$file" "$line" || offenders=$((offenders + 1))
  done < "$file"
done
if [ "$offenders" -ne 0 ]; then
  failures=$((failures + 1))
  echo "build output capture: $offenders line(s) discard a build's reason" >&2
else
  echo "build output capture: no row or helper sends a build to /dev/null, DEVNULL or a one-line pipe; every build's output is captured and printed when it fails"
fi

# The self-proof: the same matcher, over a scratch file holding the three shapes and one comment that mentions one of them.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/scratch.txt" <<'SCRATCH'
bash scripts/build-shim.sh > /dev/null
shim=$(bash scripts/build-shim-dll.sh 2>&1 | tail -1) || true
subprocess.run(["bash", "scripts/build-shim.sh"], stdout=subprocess.DEVNULL)
# bash scripts/build-shim.sh > /dev/null   (a comment, which is not an offence)
SCRATCH
caught=0
while IFS= read -r line; do
  if ! refuse_line "$work/scratch.txt" "$line" 2>/dev/null; then caught=$((caught + 1)); fi
done < "$work/scratch.txt"
if [ "$caught" -ne 3 ]; then
  failures=$((failures + 1))
  echo "build output capture: FAILED: the three refused shapes were not all recognised by the scan's own matcher ($caught of 3)" >&2
else
  echo "build output capture: the scan's own matcher recognises all three refused shapes and passes the comment, so it is not green because it matches nothing"
fi

if [ "$failures" -ne 0 ]; then
  echo "build output capture: $failures case(s) failed" >&2
  exit 1
fi
