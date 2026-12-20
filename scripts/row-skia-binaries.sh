#!/usr/bin/env bash
# The Skia archive fetch retries, and a path that cannot work says so instead of failing like a build (entry 493).
#
# A GitHub release answered 504 for the prebuilt Skia archive; skia-bindings then fell back to building Skia from source,
# which for a Windows target on a Linux host needs MSVC and cannot work. This row drives `scripts/skia-binaries.sh` with a
# stub curl, so every claim it makes is measured here rather than on a runner that is red for an unrelated reason:
#
#   * an archive that answers 504 once and then succeeds is fetched on the second attempt, and the log says `attempt 2 of 3`;
#   * an archive that never answers is refused, with the sentence naming MSVC and no source build attempted;
#   * a log that names no URL is refused with that reason, not with a fetch failure it never attempted;
#   * and the mutation: a script whose loop runs once is caught, because the first-attempt-fails case then never lands the
#     archive - which is what the retry is for.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "skia binaries: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

url=https://github.com/rust-skia/skia-binaries/releases/download/skia-bindings-0.158.0/skia-binaries-linux-x86_64-release.tar.gz
printf 'TRYING TO DOWNLOAD AND INSTALL SKIA BINARIES: skia-bindings-0.158.0/linux-x86_64-release\n  FROM: %s\n' "$url" > "$work/log.txt"

# A curl that fails the first time and succeeds afterwards, so the retry is what makes it work.
cat > "$work/flaky-curl" <<'STUB'
#!/bin/bash
out=""
while [ $# -gt 0 ]; do [ "$1" = "-o" ] && out=$2; shift; done
count_file=${STUB_COUNT:?}
n=$(( $(cat "$count_file" 2>/dev/null || echo 0) + 1 ))
echo "$n" > "$count_file"
if [ "$n" -lt 2 ]; then
  echo "curl: (22) The requested URL returned error: 504" >&2
  exit 22
fi
printf 'archive' > "$out"
STUB
chmod +x "$work/flaky-curl"

: > "$work/count"
set +e
out=$(STUB_COUNT="$work/count" SKIA_FETCH_CURL="$work/flaky-curl" SKIA_FETCH_DELAY=0 \
  bash scripts/skia-binaries.sh "$work/log.txt" "$work/mirror" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
[ "$rc" -eq 0 ] || fail "an archive that failed once and then succeeded was not fetched, so the retry did not happen"
grep -q "attempt 1 of 3 did not get the archive" <<<"$out" || fail "the first attempt's failure was not reported with its number"
grep -q "attempt 2 of 3 got the archive" <<<"$out" || fail "the successful attempt was not reported with its number"
[ -f "$work/mirror/skia-bindings-0.158.0/skia-binaries-linux-x86_64-release.tar.gz" ] ||
  fail "the archive did not land where SKIA_BINARIES_URL points"
grep -q "set SKIA_BINARIES_URL=file://" <<<"$out" || fail "the row did not say what to set so the build reads the mirror"

# A curl that never succeeds: the refusal has to name MSVC and must not claim a source build was tried.
cat > "$work/dead-curl" <<'STUB'
#!/bin/bash
echo "curl: (22) The requested URL returned error: 504" >&2
exit 22
STUB
chmod +x "$work/dead-curl"
set +e
out=$(SKIA_FETCH_CURL="$work/dead-curl" SKIA_FETCH_DELAY=0 bash scripts/skia-binaries.sh "$work/log.txt" "$work/dead2" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
[ "$rc" -ne 0 ] || fail "an archive that never arrived was reported as fetched"
grep -q "could not be fetched in 3 attempt(s)" <<<"$out" || fail "the refusal did not count the attempts"
grep -q "needs MSVC, which this host does not have" <<<"$out" || fail "the refusal did not say what a source build would need"

# A log with no URL: refused for that reason, and the same refusal sentence about the fallback.
printf 'nothing about a download here\n' > "$work/nourl.txt"
set +e
out=$(SKIA_FETCH_CURL="$work/dead-curl" bash scripts/skia-binaries.sh "$work/nourl.txt" "$work/mirror3" 2>&1)
rc=$?
set -e
[ "$rc" -ne 0 ] || fail "a log naming no URL was accepted"
grep -q "names no download URL" <<<"$out" || fail "a log naming no URL was refused without saying why"
grep -q "needs MSVC" <<<"$out" || fail "the no-URL refusal did not carry the fallback sentence"

# Proved able to fail: a copy of the script whose loop runs once cannot fetch an archive that fails first.
python3 - scripts/skia-binaries.sh "$work/once.sh" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
good = "for attempt in $(seq 1 \"$attempts\"); do"
assert text.count(good) == 1
open(dst, "w", encoding="utf-8").write(text.replace(good, "for attempt in $(seq 1 1); do", 1))
INNER
: > "$work/count2"
set +e
out=$(STUB_COUNT="$work/count2" SKIA_FETCH_CURL="$work/flaky-curl" SKIA_FETCH_DELAY=0 \
  bash "$work/once.sh" "$work/log.txt" "$work/mirror4" 2>&1)
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  fail "a copy that tries once fetched an archive that fails first, so this row does not measure the retry"
else
  echo "skia binaries: mutation - a copy that tries once cannot fetch an archive that fails first, so the retry is the check"
fi

if [ "$failures" -ne 0 ]; then
  echo "skia binaries: verdict - $failures check(s) failed"
  exit 1
fi
echo "skia binaries: the archive is retried with its attempt count printed, and a fetch that cannot succeed is refused with what a source build would need instead of attempting one"
