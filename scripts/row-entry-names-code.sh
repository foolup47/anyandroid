#!/usr/bin/env bash
# Does the newest entry name code that the commit actually contains (docs/DECISIONS.md entry 755).
#
# Why this row: a cut's entry was amended after a `git checkout -- <paths>` that restored the modified files instead of the
# base ones, so the commit still held the changes while the entry described a tree without them. Every existing row stayed
# green - the tree hash certifies HEAD against itself, the numstat row diffs HEAD against its own base, the bundle refuses a
# dirty worktree and says nothing about a commit holding the wrong content, and the quote rows check prose against the
# document. An entry describing absent code was invisible to all of them.
#
# The narrow version, deliberately: every backticked path under `crates/` or `scripts/` that the newest entry names must
# exist at HEAD, and every `scripts/row-*.sh` it names must be a file. This is not a prose-to-code oracle and does not try to
# be one - a sentence that describes behaviour is not checkable this way and is not checked. The newest entry only, because an
# older entry that names a file since renamed is a record of what was true then, not a claim about this tree.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# The real check first, then the two fixtures below: an exec here made every case after it unreachable.
python3 scripts/entry-names-code.py "$@" || exit 1
#
# Both directions, on fixtures rather than only on the record: a name that is absent and not accounted for must red, and the
# same name must pass when the entry's own diff section lists it as deleted with a count. The deletion rule exists because a
# cut that removes a script has to name it twice, and the row refused the second mention (docs/DECISIONS.md entry 896).
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 - "$work" <<'INNER'
import sys
work = sys.argv[1]
doc = open('docs/DECISIONS.md', encoding='utf-8').read()
plain = doc + """

## 999. A fixture entry naming a script that is not here

The cut removes `scripts/gate-step-request-mutation.sh` and says nothing about where it went.
"""
open(work + '/plain.md', 'w', encoding='utf-8').write(plain)
accounted = doc + """

## 999. A fixture entry naming a script that is not here

The cut removes `scripts/gate-step-request-mutation.sh`.

**1. The diff, as files and line counts.** The diff is taken against abc1234: `scripts/gate-step-request-mutation.sh` 0 added, 189 deleted. That is all 1 file(s).
"""
open(work + '/accounted.md', 'w', encoding='utf-8').write(accounted)
INNER
if python3 scripts/entry-names-code.py "$work/plain.md" > "$work/plain.txt" 2>&1; then
  echo "entry names code: a named script that is absent and unaccounted for was accepted"; exit 1
fi
grep -q 'and the entry does not list it as deleted' "$work/plain.txt" \
  || { echo "entry names code: the refusal did not say the deletion was unaccounted for: $(tail -1 "$work/plain.txt")"; exit 1; }
echo "entry names code: a named script that is absent and unaccounted for is refused, and the refusal says why"
if ! python3 scripts/entry-names-code.py "$work/accounted.md" > "$work/accounted.txt" 2>&1; then
  echo "entry names code: a named script listed as deleted with a count was still refused: $(tail -1 "$work/accounted.txt")"; exit 1
fi
echo "entry names code: the same script passes when the entry's diff section lists it as deleted with a count"
