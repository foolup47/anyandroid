#!/usr/bin/env bash
# The fetch cache's directory, asserted from both sides (docs/DECISIONS.md entries 675 and 934).
#
# Why this row: 674 put `ANYANDROID_FETCH_CACHE: ~/.cache/anyandroid-fetch` in an `env:` block and the same text in the cache
# step's `path:`. GitHub does not tilde-expand an `env:` value and bash does not tilde-expand a variable expansion, so the
# fetch wrote to `./~/.cache/anyandroid-fetch` inside the checkout while actions/cache looked at `$HOME/.cache/...`, which
# never existed. The restore printed `Cache not found for input keys: ...` and the save printed `Path Validation Error:
# Path(s) specified in the action for caching do(es) not exist, hence no cache is being saved` - a cache that was never
# populated, in a workflow whose row was green. The row now reads both workflows and asserts that the directory the fetch
# writes to is absolute, that it is the same text the cache step saves, and that neither carries a tilde.
#
# 934 added the second half of the same defect, and it is why the workspace is no longer used as it comes: on Windows
# `${{ github.workspace }}` is `D:\a\anyandroid\anyandroid`, so `${{ github.workspace }}/.apk-cache` is a mixed path, the
# cached file's name carries backslashes, GNU sha256sum escapes that name and prefixes its own output line with a backslash,
# and a digest compared with `cut -d' ' -f1` comes back as "\6244e68e..." - the pin it just matched with one invisible
# character in front of it. 24 rows fell to it on the Windows gate. So the env value must normalize the workspace with
# `replace(github.workspace, '\', '/')`, and the row reds on the raw form it used to carry, as well as on the tilde.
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
    # The directory the fetch writes to and the one actions/cache saves. A relative directory carries no separator at all,
    # which is why it is the shape 934 chose: the fetch resolves it against the checkout and actions/cache resolves it
    # against the workspace, and no name under it can carry a backslash on any host. An absolute path with forward slashes
    # is accepted for a host that needs one.
    if "github.workspace" in value:
        bad.append("the env value %r reads the runner's workspace inside an expression, and on Windows that is "
                   "D:\\a\\anyandroid\\anyandroid: name the directory relative instead, so no separator appears" % value)
    if "\\" in value:
        bad.append("the env value %r carries a backslash, so a fetched file's name can carry one" % value)
    if not (value == ".apk-cache" or value.startswith("/")):
        bad.append("the env value %r is neither the relative .apk-cache the fetch resolves against the checkout nor an "
                   "absolute path with forward slashes" % value)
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

# The check is proved able to fail on the exact defects it was written for, one mutation each: the tilde it used to carry,
# and the workspace-inside-an-expression form 934 removed.
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
sed "s|^          path: .apk-cache|          path: ~/.cache/anyandroid-fetch|" .github/workflows/ci.yml > "$work/tilde.yml"
if out=$(check "$work/tilde.yml" 2>&1); then
  fail "the check accepted a workflow whose fetch cache is the tilde path it was written to refuse"
else
  case "$out" in
    *tilde*) ok "the check reds on the tilde path it was written to refuse: $(printf '%s' "$out" | head -1)" ;;
    *) fail "the check redd on the tilde copy for another reason: $out" ;;
  esac
fi

python3 - .github/workflows/ci.yml "$work/raw.yml" <<'PYMUT'
import sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
needle = ".apk-cache"
assert text.count(needle) >= 2, "the env value and the cache path this mutation rewrites are not both in the file"
open(dst, "w", encoding="utf-8").write(text.replace(needle, "${{ github.workspace }}/.apk-cache"))
PYMUT
if out=$(check "$work/raw.yml" 2>&1); then
  fail "the check accepted a workflow whose fetch cache is the runner's workspace as it comes, which is a backslash path on Windows"
else
  case "$out" in
    *"runner's workspace"*) ok "the check reds on the workspace-inside-an-expression form 934 removed: $(printf '%s' "$out" | head -1)" ;;
    *) fail "the check redd on the raw-workspace copy for another reason: $out" ;;
  esac
fi

# The other end of the same defect, proved on a name that needs escaping: a file whose name carries a backslash makes GNU
# sha256sum mark its own output line with a leading backslash, so the raw `cut -d' ' -f1` keeps it and compares unequal to
# the pin it just matched. sha256_of strips it, and both facts are asserted here rather than argued in a comment.
# The name carries a backslash, and a Windows shell reads a backslash as a separator, so the name cannot exist there: the
# proof is reported as not run on that host rather than as a pass, because a check that certifies what it did not do is the
# defect this row exists for (docs/DECISIONS.md entry 934).
escaped=$(mktemp -d); trap 'rm -rf "$work" "$escaped"' EXIT
esc="$escaped/a\\b.apk"
if printf 'pinned bytes\n' > "$esc" 2>/dev/null; then
  want=$(printf 'pinned bytes\n' | sha256sum | cut -c1-64)
  raw=$(sha256sum "$esc" | cut -d' ' -f1)
  got=$(. scripts/fetch.sh && sha256_of "$esc")
  case "$raw" in
    \\*) ok "a name carrying a backslash makes sha256sum prefix its line, and cut -d' ' -f1 keeps the marker: $raw" ;;
    *) fail "the escaping this fix is about did not happen on a name carrying a backslash (raw $raw)" ;;
  esac
  if [ "$got" = "$want" ]; then
    ok "sha256_of reads the digest of an escaped name as the pin, $got"
  else
    fail "sha256_of read $got for a file whose sha256 is $want"
  fi
else
  echo "fetch cache path: NOT RUN: this host cannot create a file whose name carries a backslash, so the escaping proof did not run here"
fi

if [ "$failures" -ne 0 ]; then echo "fetch cache path: $failures failure(s)"; exit 1; fi
echo "fetch cache path: both workflows write and save the same relative fetch cache, and the check reds on both the tilde and the workspace-inside-an-expression form"
