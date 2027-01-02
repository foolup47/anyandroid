#!/bin/sh
# The accepts table has to describe the arms at the tree that reads it, and the row that says so has to be able to say no.
#
# Why this exists: the coverage row counted words by a Python copy of the arms' inner checks, and the copy was wrong by 2,773
# words (docs/DECISIONS.md entry 929). The table is measured from the arms instead, one free field of every row at a time
# (entry 930). A table is only better than a copy if something re-measures it, so this row re-probes at the tree it runs on
# and reds on any difference, and it proves both failures it is for: a table that disagrees with the arms, and a row whose
# free field the table does not describe.
set -Eu
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
fail=0
say() { echo "accept probe: $1"; }

out=$(python3 scripts/arm64-accept-probe.py --check 2>&1) || { printf '%s\n' "$out"; fail=$((fail + 1)); }
printf '%s\n' "$out" | tail -1

work=target/accept-probe-row
rm -rf "$work"
mkdir -p "$work"

# A table that disagrees with the arms must red, and the red has to name the row and field rather than a count.
python3 - "$work/flipped.txt" <<'PY'
import sys
out = []
done = False
for line in open('scripts/arm64-accepts-table.txt', encoding='utf-8'):
    if not done and line.strip() and not line.startswith('#'):
        fields = line.rstrip('\n').split('\t')
        if fields[5] != 'all':
            kept = fields[5].split()
            fields[5] = ' '.join(kept[1:]) if len(kept) > 1 else ' '.join(str(v) for v in range(1, 4))
            done = True
        else:
            fields[5] = 'all'
        line = '\t'.join(fields) + '\n'
    out.append(line)
open(sys.argv[1], 'w', encoding='utf-8').writelines(out)
PY
if ARM64_ACCEPTS_TABLE="$work/flipped.txt" python3 scripts/arm64-accept-probe.py --check > "$work/flipped.log" 2>&1; then
  say "FAILED: a table whose deciding field was flipped passed the check, so the check does not compare the sets"
  fail=$((fail + 1))
else
  if ! grep -q "FAILED: .*\..* accepts" "$work/flipped.log"; then
    say "FAILED: the flipped table redded without naming the row and field it disagrees on: $(tail -1 "$work/flipped.log")"
    fail=$((fail + 1))
  else
    say "the flipped table reds and names the field: $(grep -m1 'FAILED:' "$work/flipped.log")"
  fi
fi

# A row whose free field has no line is an error, which is the check the table exists for: drop one line and require a red
# that names the row and the field.
python3 - "$work/dropped.txt" <<'PY'
import sys
lines = open('scripts/arm64-accepts-table.txt', encoding='utf-8').read().splitlines(True)
out = []
dropped = False
for line in lines:
    if not dropped and line.strip() and not line.startswith('#'):
        dropped = True
        continue
    out.append(line)
open(sys.argv[1], 'w', encoding='utf-8').writelines(out)
PY
if ARM64_ACCEPTS_TABLE="$work/dropped.txt" python3 scripts/arm64-accept-probe.py --check > "$work/dropped.log" 2>&1; then
  say "FAILED: a table missing a row's free field passed the check, so an unprobed field is not an error"
  fail=$((fail + 1))
else
  if ! grep -q "no line for it" "$work/dropped.log"; then
    say "FAILED: the table with a line missing redded without naming the unprobed field: $(tail -1 "$work/dropped.log")"
    fail=$((fail + 1))
  else
    say "a free field with no line reds and is named: $(grep -m1 'FAILED:' "$work/dropped.log")"
  fi
fi

if [ "$fail" -ne 0 ]; then
  say "$fail failure(s)"
  exit 1
fi
say "the table describes the arms at this tree, and both ways it can be wrong are shown red"
