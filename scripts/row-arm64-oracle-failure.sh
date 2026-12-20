#!/usr/bin/env bash
# The arm64 rows' oracle install fails out loud, and a pip that installs nothing is refused (docs/DECISIONS.md 487, 488).
#
# On e23af32 every arm64 row died in 30 ms with exit 2 and no output: `pip` printed nothing anywhere in the log, and the
# failure surfaced later as `ImportError: cannot import name 'Uc' from 'unicorn' (unknown location)`, which is what a
# half-written `--target` install leaves behind. Two things have to hold, and this row drives both with a python3 that
# lies the way the runner's pip did:
#
#   * a pip that fails is quoted line by line, and the row stops with a message that names the cause (entry 487);
#   * a pip that exits 0 and installs nothing is refused, because `import unicorn` succeeds against an empty `unicorn`
#     directory and the helper used to call that usable (entry 488).
#
# The mutation at the end is the point of the second one: a copy of the helper whose check is `import unicorn` accepts
# the same lying pip, so the check is what refuses it and not something else in the way.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    echo "arm64 oracle failure: skipped, the oracle install this row drives is the Linux rows' and this host is $platform"
    exit 0
    ;;
esac
failures=0
fail() { echo "arm64 oracle failure: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# A python3 whose pip refuses, with a message pip would really print.
mkdir -p "$work/refusing"
cat > "$work/refusing/python3" <<INNER
#!/bin/bash
for arg in "\$@"; do
  if [ "\$arg" = "pip" ]; then
    echo "ERROR: Could not find a version that satisfies the requirement unicorn==2.0.1.post1" >&2
    exit 2
  fi
done
exec "$(command -v python3)" "\$@"
INNER
chmod +x "$work/refusing/python3"

# A python3 whose pip succeeds and leaves an empty `unicorn` directory: the state the runner was in.
mkdir -p "$work/lying"
cat > "$work/lying/python3" <<INNER
#!/bin/bash
for arg in "\$@"; do
  if [ "\$arg" = "pip" ]; then
    target=""
    prev=""
    for a in "\$@"; do
      [ "\$prev" = "--target" ] && target=\$a
      prev=\$a
    done
    case " \$* " in
      *" install "*) [ -n "\$target" ] && mkdir -p "\$target/unicorn"; echo "Successfully installed unicorn-2.0.1.post1"; exit 0 ;;
      *) echo "Saved nothing to the wheel directory"; exit 0 ;;
    esac
  fi
done
exec "$(command -v python3)" "\$@"
INNER
chmod +x "$work/lying/python3"

cat > "$work/driver.sh" <<INNER
#!/bin/bash
set -euo pipefail
cd "$PWD"
. scripts/arm64-oracle.sh
install_arm64_oracle "$work/oracle" "harness"
INNER
chmod +x "$work/driver.sh"

# Check 1: a pip that fails is quoted, and the helper stops with the status and the cause.
set +e
out=$(PATH="$work/refusing:$PATH" bash "$work/driver.sh" 2>&1)
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  fail "a failing pip produced a successful oracle install, so the helper cannot fail for the reason it names"
elif grep -q "the oracle install failed with status 2" <<<"$out" && grep -q "pip: ERROR: Could not find a version" <<<"$out"; then
  echo "arm64 oracle failure: a pip that fails is quoted and the helper stops with the status and the cause"
else
  fail "the helper stopped, but not with pip's own words: $out"
fi

# Check 2: a pip that exits 0 and installs nothing is refused, and the sentence says what is wrong.
set +e
out=$(PATH="$work/lying:$PATH" bash "$work/driver.sh" 2>&1)
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  fail "a pip that exited 0 and installed nothing produced a usable oracle, which is the state every arm64 row died in"
elif grep -q "the oracle is present at $work/oracle/py but not usable" <<<"$out"; then
  echo "arm64 oracle failure: a pip that exits 0 and installs nothing is refused as present but not usable"
  printf '%s\n' "$out" | sed 's/^/  /'
else
  fail "the helper refused the lying pip without saying the oracle is present but not usable: $out"
fi

# Check 3: a cached install that cannot be used is replaced rather than trusted, and the log says so.
rm -rf "$work/oracle"
mkdir -p "$work/oracle/py/unicorn"
set +e
out=$(PATH="$work/refusing:$PATH" bash "$work/driver.sh" 2>&1)
rc=$?
set -e
if grep -q "the oracle at $work/oracle/py is present but not usable" <<<"$out" && grep -q "so it is being replaced rather than used" <<<"$out"; then
  if grep -q "the oracle install failed with status 2" <<<"$out"; then
    echo "arm64 oracle failure: a cached install that cannot be used is named, replaced, and the pip that then fails is quoted"
  else
    fail "the cached install was replaced but the failing pip was not quoted: $out"
  fi
else
  fail "a cached install that cannot be used was not reported as present but not usable: $out"
fi

# Proved able to fail: a copy of the helper whose check is the old `import unicorn` accepts the same lying pip.
python3 - "$PWD/scripts/arm64-oracle.sh" "$work/weak-oracle.sh" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
start = text.index("oracle_usable() {")
end = text.index("\n}\n", start) + 3
weak = '''oracle_usable() {
  PYTHONPATH="$1${PYTHONPATH:+:$PYTHONPATH}" python3 -c 'import unicorn' 2>"$2"
}
'''
open(dst, "w", encoding="utf-8").write(text[:start] + weak + text[end:])
INNER
rm -rf "$work/oracle"
sed -i "s|. scripts/arm64-oracle.sh|. $work/weak-oracle.sh|" "$work/driver.sh"
set +e
out=$(PATH="$work/lying:$PATH" bash "$work/driver.sh" 2>&1)
rc=$?
set -e
if grep -q "not usable" <<<"$out"; then
  fail "a copy of the helper with the old \`import unicorn\` check still refused the lying pip, so this row does not measure that check: $out"
else
  echo "arm64 oracle failure: mutation - a copy that checks only that the name resolves takes the lying pip as an install, so the check this row asserts is the one that refuses it"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 oracle failure: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 oracle failure: the oracle install prints what pip said, a pip that installs nothing is refused as present but not usable, and a copy that only resolves the name accepts it"
