#!/usr/bin/env bash
# The arm64 rows' oracle install fails out loud (docs/DECISIONS.md entry 487).
#
# On e23af32 every arm64 row died in 30 ms with exit 2 and no output: `pip` printed nothing anywhere in the log, and the
# failure surfaced later as `ImportError: cannot import name 'Uc' from 'unicorn' (unknown location)`, which is what a
# half-written `--target` install leaves behind. A row that installs a dependency at run time has to print what the install
# said, so this row proves the helper does: a pip that fails is quoted line by line and the row stops with a message that
# names the cause, and a helper that printed nothing would fail this check.
set -euo pipefail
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
mkdir -p "$work/bin"
cat > "$work/bin/python3" <<INNER
#!/bin/bash
for arg in "\$@"; do
  if [ "\$arg" = "pip" ]; then
    echo "ERROR: Could not find a version that satisfies the requirement unicorn==2.0.1.post1" >&2
    exit 2
  fi
done
exec "$(command -v python3)" "\$@"
INNER
chmod +x "$work/bin/python3"

cat > "$work/driver.sh" <<INNER
#!/bin/bash
set -euo pipefail
cd "$PWD"
. scripts/arm64-oracle.sh
install_arm64_oracle "$work/py" "harness"
INNER
chmod +x "$work/driver.sh"
set +e
out=$(PATH="$work/bin:$PATH" bash "$work/driver.sh" 2>&1)
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  fail "a failing pip produced a successful oracle install, so the helper cannot fail for the reason it names"
else
  if grep -q "the oracle install failed with status 2" <<<"$out" && grep -q "pip: ERROR: Could not find a version" <<<"$out"; then
    echo "arm64 oracle failure: a pip that fails is quoted and the helper stops with the status and the cause"
  else
    fail "the helper stopped, but not with pip's own words: $out"
  fi
fi

# Proved able to fail: a helper that discards pip's output passes the same question through silently.
python3 - "$PWD/scripts/arm64-oracle.sh" "$work/quiet-oracle.sh" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = '''      echo "$who: the oracle install failed with status $rc, and this is everything pip said:"
      printf '%s\\n' "$out" | sed 's/^/  pip: /' | tail -25'''
assert text.count(good) == 1
open(dst, "w", encoding="utf-8").write(text.replace(good, '      echo "$who: the oracle install failed with status $rc"', 1))
INNER
sed -i "s|. scripts/arm64-oracle.sh|. $work/quiet-oracle.sh|" "$work/driver.sh"
out=$(PATH="$work/bin:$PATH" bash "$work/driver.sh" 2>&1) || true
if grep -q "pip: ERROR" <<<"$out"; then
  fail "a copy of the helper that drops pip's output still printed it, so this check does not measure the quoting"
else
  echo "arm64 oracle failure: mutation - a copy that drops pip's output says nothing about what pip said, which is the failure this row exists for"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 oracle failure: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 oracle failure: the oracle install prints what pip said and stops with the cause, and a copy that stays quiet is refused"
