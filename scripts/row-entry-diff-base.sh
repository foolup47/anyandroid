#!/bin/bash
# The base an entry's diff section names must be this commit's own parent, and a record that states another base is refused
# (docs/DECISIONS.md entry 850). `row-entry-numstat.py` recomputes against the stated base, so it cannot see this: a reader
# agreeing with a producer about the wrong thing is still agreement.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

python3 scripts/entry-diff-base.py
# The case that proves the row can fail for the reason it names: a copy of the record whose newest diff section names a
# different commit. It is built here rather than described, and it is removed before the row ends.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 - "$work/DECISIONS.md" <<'PY'
import re
import sys

text = open("docs/DECISIONS.md", encoding="utf-8").read()
starts = [m.start() for m in re.finditer(r"^## \d+\.", text, re.M)]
newest = text[starts[-1]:]
altered = re.sub(r"against ([0-9a-f]{7,40})", "against 0000000000000000000000000000000000000000", newest, count=1)
open(sys.argv[1], "w", encoding="utf-8").write(text[: starts[-1]] + altered)
PY
if python3 scripts/entry-diff-base.py --file "$work/DECISIONS.md" > "$work/out.txt" 2>&1; then
  echo "entry diff base: FAILED: a record whose newest entry names a different base passed" >&2
  exit 1
fi
sed 's/^/entry diff base: mutated: /' "$work/out.txt"
echo "entry diff base: the newest entry's diff base is this commit's parent, and a record naming another base is refused"
