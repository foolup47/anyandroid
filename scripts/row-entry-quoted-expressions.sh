#!/usr/bin/env bash
# Does the newest entry's quoted `${{ ... }}` expression still equal the workflow file that carries it (docs/DECISIONS.md
# entry 921).
#
# Why this row: entry 920 quoted the concurrency group one revision before the three workflow files carried it, and every
# row stayed green. The lines are inline code, so the fence coverage guard never sees them, and no other row compares an
# entry to a file it names - the entry's own sentence said the comparison had been run, which was true of the build and
# false as a claim about the gate.
#
# The narrow version, deliberately: every inline-code span in the newest entry that begins `${{` must equal a value some
# workflow carries for `group` or `cancel-in-progress`. It does not know which file a bare expression came from and does not
# try to; the three workflows carry one expression on purpose, and demanding a particular file would refuse a correct entry
# the moment a fourth workflow joined them. A sentence describing behaviour is not checkable this way and is not checked.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
python3 scripts/entry-quoted-expressions.py "$@" || exit 1
# The comparison has to be able to fail, so the fixture mutates one quoted expression and requires a refusal. A check that
# cannot fail is the defect this row exists for, and this is where that is proved rather than asserted.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 - "$work" <<'INNER'
import pathlib, sys
work = sys.argv[1]
doc = open('docs/DECISIONS.md', encoding='utf-8').read()
# The expression a workflow actually carries, taken from the files rather than typed, so the fixture tests the comparison
# and not a string that happens to match one.
values = []
for path in sorted(pathlib.Path('.github/workflows').glob('*.yml')):
    for line in path.read_text(encoding='utf-8').splitlines():
        stripped = line.strip()
        for key in ('group: ', 'cancel-in-progress: '):
            if stripped.startswith(key):
                values.append(stripped[len(key):])
if not values:
    raise SystemExit('no workflow carries a group or cancel-in-progress value, so the fixture cannot run')
expr = values[0]
good = doc + "\n\n## 999. A fixture entry\n\nThe group is `" + expr + "`.\n"
bad = doc + "\n\n## 999. A fixture entry\n\nThe group is `" + expr.replace('github.workflow', 'github.workflowx', 1) + "`.\n"
open(work + '/good.md', 'w', encoding='utf-8').write(good)
open(work + '/bad.md', 'w', encoding='utf-8').write(bad)
INNER
if ! python3 scripts/entry-quoted-expressions.py --doc "$work/good.md" > "$work/good.txt" 2>&1; then
  echo "entry quoted expressions: a correct expression in a fixture entry was refused: $(tail -1 "$work/good.txt")"; exit 1
fi
echo "entry quoted expressions: a correct expression in a fixture entry passes"
if python3 scripts/entry-quoted-expressions.py --doc "$work/bad.md" > "$work/bad.txt" 2>&1; then
  echo "entry quoted expressions: a mutated expression was accepted, so the comparison proves nothing"; exit 1
fi
grep -q 'no workflow carries it' "$work/bad.txt" \
  || { echo "entry quoted expressions: the refusal did not name the unmatched expression: $(tail -1 "$work/bad.txt")"; exit 1; }
echo "entry quoted expressions: a mutated expression is refused and the refusal names it"
