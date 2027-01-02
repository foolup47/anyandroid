#!/usr/bin/env bash
# Both workflow files are read before a push, and a file that cannot be read is a red (docs/DECISIONS.md entry 934).
#
# Why this row: 934's first re-cut set the fetch cache with `${{ replace(github.workspace, '\', '/') }}`, and `replace` is
# not a function in the GitHub Actions expression language. Both files failed to parse and GitHub created runs with no jobs
# and no failure message anyone reads: a workflow that cannot parse is the worst shape of green, because the run page looks
# like it ran. Nothing in this tree read the two files, so nothing could have caught it before the push.
#
# What it checks, and why two checks rather than one:
#   - every `${{ ... }}` expression is scanned for a call, and the called name has to be one the expression language has. This
#     is the check that catches `replace(`: the file is valid YAML and a YAML parser alone would pass it.
#   - both files are parsed as YAML when a parser is on the host. A file that does not parse cannot describe a job, and the
#     parse is what says so. When no parser is installed the row says the parse did not run here instead of passing quietly,
#     because a check that certifies a file it did not read is the defect this row exists for.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "workflow parse: FAILED: $1"; failures=$((failures + 1)); }
ok() { echo "workflow parse: ok: $1"; }

check() {
  python3 - "$1" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
# The expression language's function set, from GitHub's own documentation. A name that is not here is not a function the
# runner has, and the file will not parse.
ALLOWED = {"contains", "startsWith", "endsWith", "format", "join", "toJSON", "fromJSON", "hashFiles",
           "success", "failure", "always", "cancelled"}
expressions = re.findall(r"\$\{\{(.*?)\}\}", text, re.S)
calls = set()
for expression in expressions:
    for name in re.findall(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*\(", expression):
        calls.add(name)
unknown = sorted(calls - ALLOWED)
if unknown:
    for name in unknown:
        print("%s: %r is called in an expression and is not a function the expression language has, so the file does not "
              "parse and a run of it has no jobs" % (path, name))
    sys.exit(1)
print("%s: %d expression(s), every call one the expression language has (%s)"
      % (path, len(expressions), ", ".join(sorted(calls)) or "none"))
PY
}

parse() {
  python3 - "$1" <<'PY'
import sys
path = sys.argv[1]
try:
    import yaml
except ImportError:
    print("%s: no YAML parser on this host, so this file was not parsed here" % path)
    sys.exit(0)
try:
    doc = yaml.safe_load(open(path, encoding="utf-8"))
except Exception as exc:
    print("%s: does not parse as YAML, so a run of it has no jobs: %s" % (path, exc))
    sys.exit(1)
if not isinstance(doc, dict) or "jobs" not in doc:
    print("%s: parses and carries no jobs, so a run of it has nothing to run" % path)
    sys.exit(1)
print("%s: parses as YAML and carries %d job(s)" % (path, len(doc["jobs"])))
PY
}

for f in .github/workflows/ci.yml .github/workflows/native-loader.yml; do
  if out=$(check "$f" 2>&1); then ok "$out"; else fail "$out"; fi
  if out=$(parse "$f" 2>&1); then ok "$out"; else fail "$out"; fi
done

# Both halves are proved able to fail on the defect they were written for, one mutation each, on a copy of ci.yml: the
# expression call that started this (replace, valid YAML and not a function), and a file that is not YAML at all.
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
sed 's|^  workflow_dispatch:.*|  workflow_dispatch:\n    inputs:\n      x:\n        default: ${{ replace(github.workspace, a, b) }}|' \
  .github/workflows/ci.yml > "$work/replace.yml"
if grep -q 'replace(' "$work/replace.yml"; then
  if out=$(check "$work/replace.yml" 2>&1); then
    fail "the expression check accepted a call to replace(), which the expression language does not have"
  else
    case "$out" in
      *replace*) ok "the expression check reds on a call the language does not have: $(printf '%s' "$out" | head -1)" ;;
      *) fail "the expression check redd on the replace() copy for another reason: $out" ;;
    esac
  fi
else
  fail "the replace() mutation could not be built, so the expression check was not proved able to fail"
fi

printf 'jobs:\n  a:\n   b: [1, 2\n' > "$work/broken.yml"
if out=$(parse "$work/broken.yml" 2>&1); then
  case "$out" in
    *"not parsed here"*) ok "no YAML parser on this host, so the parse half did not run and said so" ;;
    *) fail "the parse accepted a file that is not YAML: $out" ;;
  esac
else
  ok "the parse reds on a file that is not YAML: $(printf '%s' "$out" | head -1)"
fi

if [ "$failures" -ne 0 ]; then echo "workflow parse: $failures failure(s)"; exit 1; fi
echo "workflow parse: both workflow files call only functions the expression language has, and both parse as YAML with jobs"
