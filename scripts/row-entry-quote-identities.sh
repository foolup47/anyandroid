#!/usr/bin/env bash
# A quoted compiler identity in the newest entry is one the tree records, or the entry says it is an experiment
# (docs/DECISIONS.md entry 613).
#
# Why: three bundles in a row (608, 610, 611) carried a sentence about a line the builder had produced itself, written down
# as the line it expected rather than the line that was printed. The log that produced a quoted line is not in the tree, so
# "does this quoted line appear in a recorded log" has no mechanical answer here; the class that actually failed does. An
# entry that quotes `came from "clang version X"` must name an identity some fixture's compiler.txt records, and an entry
# that quotes the reverse experiment with its halves swapped must say it is one.
#
# What this does not cover, said here rather than left to a reader: quoted row output that is not a compiler identity is
# not checked at all. A wrong quoted `RAN and equal` would pass this row.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "entry quote identities: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if ! out=$(python3 scripts/entry-quote-identities.py docs/DECISIONS.md fixtures 2>&1); then
  printf '%s\n' "$out" | sed 's/^/entry quote identities: /'
  fail "the newest entry quotes a compiler identity nothing records, and does not say it is an experiment"
else
  printf '%s\n' "$out" | sed 's/^/entry quote identities: /'
fi

# The refusals, through the same program, on copies: the 610 shape (an identity nothing records), the 611 shape (the reverse
# experiment with its labelling stripped), the shape the widening was for (an identity quoted with no `came from` or
# `compiler is` in front of it), and the shape that names a fixture while quoting another fixture's record. Each must be
# refused, and the entry that quotes no identity must be a stated empty rather than a pass that claims a check ran.
python3 - "$work" <<'PY'
import pathlib
import sys
work = pathlib.Path(sys.argv[1])
text = pathlib.Path('docs/DECISIONS.md').read_text()
entry = text[text.index('## 611.'):text.index('## 612.')]
(work / 'fabricated.md').write_text(entry.replace('came from "clang version 14.0.0-1ubuntu1.1"', 'came from "clang version 21.1.0"'))
reverse = entry.replace('The reverse experiment - this box with `compiler.txt` hand-written to a version the box is not - reads', 'The same line reads')
reverse = reverse.replace('; it is an experiment and not a log line', '')
(work / 'reverse.md').write_text(reverse)
(work / 'empty.md').write_text('## 999. An entry that quotes no identity\n\nNothing to attribute here.\n')
(work / 'bare.md').write_text('## 999. A bare identity\n\nThe fixture records `clang version 55.5.5`, and nothing in the tree does.\n')
# Two synthetic fixtures recording different compilers, so "recorded somewhere" is not enough: the fixture the sentence
# names has to be the one that records the identity it quotes.
for rung, identity in (('aa', 'clang version 11.1.1'), ('bb', 'clang version 22.2.2')):
    d = work / 'fixtures' / 'arm64' / rung / 'prebuilt'
    d.mkdir(parents=True)
    (d / 'compiler.txt').write_text(identity + '\n')
(work / 'scoped.md').write_text('## 999. The wrong fixture\n\nfixtures/arm64/aa/ records `clang version 22.2.2`, which is bb\'s.\n')
PY
for case in fabricated reverse bare; do
  if python3 scripts/entry-quote-identities.py "$work/$case.md" fixtures > "$work/$case.out" 2>&1; then
    fail "the $case entry was accepted, so a quoted identity nothing records is not a check this row runs"
  else
    echo "entry quote identities: the $case entry was refused: $(grep -m1 'unattributable' "$work/$case.out" | sed 's/^entry-quote-identities: //')"
  fi
done
if python3 scripts/entry-quote-identities.py "$work/scoped.md" "$work/fixtures" > "$work/scoped.out" 2>&1; then
  fail "an entry naming one fixture and quoting another fixture's compiler was accepted, so the check is still 'recorded somewhere'"
else
  echo "entry quote identities: the scoped entry was refused: $(grep -m1 'names fixtures' "$work/scoped.out" | sed 's/^entry-quote-identities: //')"
fi
if ! empty=$(python3 scripts/entry-quote-identities.py "$work/empty.md" fixtures 2>&1); then
  fail "an entry that quotes no identity was refused rather than reported as an empty check"
else
  echo "entry quote identities: an entry with no quoted identity is a stated empty: $(printf '%s' "$empty" | sed 's/^entry-quote-identities: //')"
fi

if [ "$failures" -ne 0 ]; then
  echo "entry quote identities: verdict - $failures check(s) failed"
  exit 1
fi
echo "entry quote identities: the newest entry's quoted compiler identities are attributable, and every refusal this row names was exercised rather than described"
