#!/usr/bin/env bash
# The object fetch retries once, and only for an environment (docs/DECISIONS.md entry 715).
#
# On 2026-12-22 the Windows gate skipped the arm row in one second because the object fetch failed, and the same host fetched
# the same pinned object two minutes later in the same job: a transient failure removed a row from a green run and the word
# "skip" hid it. The fetch now attempts twice and prints the first failure, the retry's outcome, and both attempts when the
# second one fails. This row drives that with stubs, so it needs no network, and it proves three things the change claims:
# an environment is attempted exactly twice, a changed pinned input is attempted exactly once, and a retry that succeeds is
# reported as a success rather than as a skip.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "arm64 object retry: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Each stub counts its own invocations, so the row can assert how many attempts happened rather than inferring it from text.
stub() {  # stub <path> <exit-on-call-1> <exit-on-call-2>
  local path=$1 first=$2 second=$3
  cat > "$path" <<STUB
#!/usr/bin/env bash
n=\$(cat "$work/calls" 2>/dev/null || echo 0)
n=\$((n + 1))
echo "\$n" > "$work/calls"
if [ "\$n" -eq 1 ]; then echo "stub: the fetch failed on attempt 1"; exit $first; fi
echo "stub: the fetch on attempt \$n"
exit $second
STUB
  chmod +x "$path"
}

run_fetch() {  # run_fetch <stub> -> sets rc, err
  : > "$work/calls"
  rc=0
  A5_CACHE="$work/cache" A5_APK_CMD="bash $1" bash scripts/arm64-object.sh >/dev/null 2>"$work/err" || rc=$?
  err=$(cat "$work/err")
}

# 1. An environment, twice: two attempts, both named, and the exit the rows turn into a skip.
stub "$work/env.sh" 2 2
run_fetch "$work/env.sh"
calls=$(cat "$work/calls")
if [ "$rc" -eq 3 ] && [ "$calls" -eq 2 ] \
  && grep -q "attempt 1 of 2 failed:" <<<"$err" && grep -q "attempt 2 of 2 failed:" <<<"$err" \
  && grep -q "both attempts failed and this is an environment" <<<"$err"; then
  echo "arm64 object retry: an environment is attempted twice, both attempts are named, and it exits 3"
else
  fail "an environment was not attempted twice and named (exit $rc, $calls call(s)): $err"
fi
# The exit-3 path also writes the marker the read-only rows quote, and the line it carries has to be this fetch's own reason:
# a marker holding another run's words would be printed by three rows as the words of a fetch they did not see (docs/
# DECISIONS.md entry 757). The drive removes it afterwards, because the failure it just made is its stub's and not a fact
# about this workspace: left behind, it redded `scripts/row-degraded-mode.sh` later in the same gate run, where the correct
# answer was a plain skip (docs/DECISIONS.md entry 757).
marker=target/fetch-failed
want="the pinned APK is not at $work/cache/net.minetest.minetest_5180001.apk, so the object could not be fetched, which is an environment"
if [ -f "$marker" ] && case "$(head -1 "$marker")" in "$want"*) true;; *) false;; esac; then
  echo "arm64 object retry: the failed fetch left $marker carrying that fetch's own reason, which the read-only rows quote"
else
  fail "the exit-3 path left no marker, or one whose first line is not this fetch's reason: $(head -1 "$marker" 2>/dev/null || echo 'no file')"
fi
rm -f "$marker"

# 2. A changed pinned input is not transient: one attempt, named as not retried, and the red the rows turn into a failure.
stub "$work/changed.sh" 1 2
run_fetch "$work/changed.sh"
calls=$(cat "$work/calls")
if [ "$rc" -eq 1 ] && [ "$calls" -eq 1 ] && grep -q "attempt 1 of 1 failed and is not retried" <<<"$err"; then
  echo "arm64 object retry: a changed pinned input is attempted once and is not retried, and it exits 1"
else
  fail "a changed pinned input was retried or not named (exit $rc, $calls call(s)): $err"
fi

# 3. A retry that succeeds is a success. The second attempt has to leave the pinned APK in the cache, so this case needs the
# APK the a5 rows already fetched; where it is absent the case says so rather than passing over nothing.
real_apk=${A5_CACHE:-$HOME/.cache/a5}/net.minetest.minetest_5180001.apk
if [ -f "$real_apk" ]; then
  cat > "$work/flaky.sh" <<STUB
#!/usr/bin/env bash
n=\$(cat "$work/calls" 2>/dev/null || echo 0)
n=\$((n + 1))
echo "\$n" > "$work/calls"
mkdir -p "$work/cache"
if [ "\$n" -eq 1 ]; then echo "stub: the fetch failed on attempt 1"; exit 2; fi
cp "$real_apk" "$work/cache/net.minetest.minetest_5180001.apk"
echo "stub: the fetch on attempt \$n succeeded"
exit 0
STUB
  chmod +x "$work/flaky.sh"
  run_fetch "$work/flaky.sh"
  calls=$(cat "$work/calls")
  if [ "$rc" -eq 0 ] && [ "$calls" -eq 2 ] \
    && grep -q "attempt 1 of 2 failed:" <<<"$err" && grep -q "attempt 2 of 2 succeeded:" <<<"$err"; then
    echo "arm64 object retry: a first failure followed by a success is attempted twice and reported as a success"
  else
    fail "a retry that succeeded was not reported as a success (exit $rc, $calls call(s)): $err"
  fi
else
  echo "arm64 object retry: skipped unexpectedly, case 3: there is no pinned APK at $real_apk on this host to hand the second attempt"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 object retry: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 object retry: the fetch attempts an environment exactly twice and a changed pinned input exactly once, and names every attempt"
