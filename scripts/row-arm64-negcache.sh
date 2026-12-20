#!/usr/bin/env bash
# The negative cache, shown doing the three things a cache of refusals has to do (docs/DECISIONS.md entry 640): what was
# refused and cached, what invalidated it, and what the second lookup returned. The example prints those three lines and
# then its own verdict, and the row runs it twice - once as written, once with the generation bump suppressed, where the
# refusal must outlive the code it refused and the example must fail.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
fail() {
  echo "negcache: FAILED: $*"
  failures=$((failures + 1))
}

cargo run -q -p anyandroid-arm64 --example negcache > "$work/live.txt" 2>&1 || {
  cat "$work/live.txt"
  fail "the example exited non-zero on the tree as it stands"
}
sed 's/^/negcache: /' "$work/live.txt"
for line in "cached refusals 1" "refused from cache 1, builder asked 1 time" "blocks built 1, refusals held 0"; do
  if grep -qF "$line" "$work/live.txt"; then
    echo "negcache: ok: the cache printed \"$line\""
  else
    fail "the cache did not print \"$line\", so one of the three things this row is for was not shown"
  fi
done

# The generation bump suppressed: the key still matches, and the word check is what stops the stale refusal being served.
# That is the case entry 640 is about - a cache that refuses by address alone would keep refusing a word that had been
# rewritten under it - so the example must still succeed here, for the reason the row prints.
if cargo run -q -p anyandroid-arm64 --example negcache -- --no-bump > "$work/nobump.txt" 2>&1; then
  echo "negcache: ok: with the generation bump suppressed the refusal still does not outlive the word it refused, because the cache is keyed on the word as well as on the granules"
else
  sed 's/^/negcache: /' "$work/nobump.txt"
  fail "with the generation bump suppressed the cache served a stale refusal, so it refuses by address rather than by content"
fi

# And the verdict has to be able to fail: with the word check removed from a copy of the cache, the same example must
# report the stale refusal and exit non-zero. A copy, because this is the source under test rather than the row.
cp crates/arm64/src/cache.rs "$work/cache.rs.keep"
python3 - "$work" <<'PY'
import sys
path = "crates/arm64/src/cache.rs"
text = open(path).read()
old = "                if refusal.word == word {"
assert text.count(old) == 1
open(path, "w").write(text.replace(old, "                if true {"))
PY
if cargo run -q -p anyandroid-arm64 --example negcache -- --no-bump > "$work/mutant.txt" 2>&1; then
  fail "with the word check removed from the cache the example still reported success, so its verdict is not sensitive to the check it names"
else
  grep -q 'FAILED: the cache did not behave' "$work/mutant.txt" || fail "the mutant failed without saying why"
  echo "negcache: ok: with the word check removed the stale refusal is served and the example says so"
fi
cp "$work/cache.rs.keep" crates/arm64/src/cache.rs
cargo build -q -p anyandroid-arm64 > /dev/null 2>&1 || fail "the cache did not build again after the mutation was restored"

if [ "$failures" -ne 0 ]; then
  echo "negcache: verdict - $failures check(s) failed"
  exit 1
fi
echo "negcache: verdict - the refusal was cached, served once, and did not outlive the code it refused"
