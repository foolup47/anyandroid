#!/usr/bin/env bash
# The fetch cache's directory, asserted from both sides (docs/DECISIONS.md entry 675).
#
# Why this row: 674 put `ANYANDROID_FETCH_CACHE: ~/.cache/anyandroid-fetch` in an `env:` block and the same text in the cache
# step's `path:`. GitHub does not tilde-expand an `env:` value and bash does not tilde-expand a variable expansion, so the
# fetch wrote to `./~/.cache/anyandroid-fetch` inside the checkout while actions/cache looked at `$HOME/.cache/...`, which
# never existed. The restore printed `Cache not found for input keys: ...` and the save printed `Path Validation Error:
# Path(s) specified in the action for caching do(es) not exist, hence no cache is being saved` - a cache that was never
# populated, in a workflow whose row was green. The row now reads both workflows and asserts that the directory the fetch
# writes to is absolute, that it is the same text the cache step saves, and that neither carries a tilde.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "fetch cache path: FAILED: $1"; failures=$((failures + 1)); }
ok() { echo "fetch cache path: ok: $1"; }

check() {
  python3 - "$1" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
env = [m.strip() for m in re.findall(r"ANYANDROID_FETCH_CACHE:\s*(.+?)\s*$", text, re.M)]
saves = [m.strip() for m in re.findall(r"^\s*path:\s*(.+?)\s*$", text, re.M)
         if "apk-cache" in m or "anyandroid-fetch" in m]
if not env:
    print("no ANYANDROID_FETCH_CACHE in %s" % path); sys.exit(1)
if not saves:
    print("no cache path naming the fetch cache in %s" % path); sys.exit(1)
bad = []
for value in env:
    if "~" in value:
        bad.append("the env value %r carries a tilde, which the runner does not expand" % value)
    if not (value.startswith("${{ github.workspace }}/") or value.startswith("/")):
        bad.append("the env value %r is not absolute" % value)
for value in saves:
    if "~" in value:
        bad.append("the cache path %r carries a tilde, which actions/cache does not expand the way the fetch does" % value)
    if value not in env:
        bad.append("the cache path %r is not the directory the fetch writes to (%r)" % (value, env))
if bad:
    for line in bad:
        print("%s: %s" % (path, line))
    sys.exit(1)
print("%s: env %s and cache path %s" % (path, env[0], saves[0]))
PY
}

for f in .github/workflows/ci.yml .github/workflows/native-loader.yml; do
  if out=$(check "$f" 2>&1); then ok "$out"; else fail "$out"; fi
done

# The check is proved able to fail on the exact defect it was written for: a copy carrying the tilde it used to carry.
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
sed 's|\${{ github.workspace }}/.apk-cache|~/.cache/anyandroid-fetch|g' .github/workflows/ci.yml > "$work/ci.yml"
if out=$(check "$work/ci.yml" 2>&1); then
  fail "the check accepted a workflow whose fetch cache is the tilde path it was written to refuse"
else
  case "$out" in
    *tilde*) ok "the check reds on the tilde path it was written to refuse: $(printf '%s' "$out" | head -1)" ;;
    *) fail "the check redd on the tilde copy for another reason: $out" ;;
  esac
fi

if [ "$failures" -ne 0 ]; then echo "fetch cache path: $failures failure(s)"; exit 1; fi
echo "fetch cache path: both workflows write and save the same absolute fetch cache, and the check reds on the tilde"
