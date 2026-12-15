#!/bin/bash
# Are the decision entries numbered once each, in order?
#
# A duplicate number makes every citation into the record ambiguous, and nothing checked it: two entries numbered 438
# were pushed before anyone noticed, and the citations guard only caught the code comments that cited the number the
# file did not have (docs/DECISIONS.md entry 441). This row reads every heading in the file, requires the numbers to
# increase strictly, and requires any known duplicate to still be exactly where it is recorded - so the exception is
# checked too, and an exception that stops being true fails rather than sitting there.
set -euo pipefail
cd "$(dirname "$0")/.."
doc=docs/DECISIONS.md
failures=0
fail() { echo "entry numbers: FAILED: $1"; failures=$((failures + 1)); }
# The headings that are already pushed and do not increase, recorded by line: entry 323 sits between 327 and 328, and two
# entries are numbered 438, which entry 440 documents. Anything else is a new defect.
known_duplicates="438:23983 438:24003"
known_decreases="323:21224"
headings=$(grep -n '^## [0-9][0-9]*\.' "$doc" | sed 's/^\([0-9]*\):## \([0-9]*\)\..*/\2:\1/')
count=$(printf '%s\n' "$headings" | wc -l)
# Two different defects, counted separately: a number used twice (both of its lines are named, so the pair is visible)
# and a heading whose number is lower than the one before it.
duplicates=$(printf '%s\n' $headings | cut -d: -f1 | sort | uniq -d | while read -r number; do
  printf '%s\n' $headings | awk -F: -v n="$number" '$1 == n { print $0 }'
done | LC_ALL=C sort | paste -sd' ' -)
previous=""
decreases=""
for heading in $headings; do
  number=${heading%%:*}
  if [ -n "$previous" ] && [ "$number" -lt "$previous" ]; then
    decreases="${decreases:+$decreases }$heading"
  fi
  previous=$number
done
decreases=$(printf '%s\n' $decreases | LC_ALL=C sort | paste -sd' ' -)
known_duplicates=$(printf '%s\n' $known_duplicates | LC_ALL=C sort | paste -sd' ' -)
known_decreases=$(printf '%s\n' $known_decreases | LC_ALL=C sort | paste -sd' ' -)
if [ "$known_duplicates" != "$duplicates" ]; then
  fail "the numbers used twice are '$duplicates' and the recorded ones are '$known_duplicates'"
fi
if [ "$known_decreases" != "$decreases" ]; then
  fail "the headings that go backwards are '$decreases' and the recorded ones are '$known_decreases'"
fi
for entry in $known_duplicates $known_decreases; do
  line=${entry##*:}
  number=${entry%%:*}
  line_text=$(sed -n "${line}p" "$doc")
  case "$line_text" in
    "## ${number}."*) : ;;
    *) fail "the recorded heading $entry is not at line $line of $doc any more" ;;
  esac
done
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "entry numbers: $count heading(s) read, no number used twice except the recorded pair ($known_duplicates), no heading below the one before it except the recorded one ($known_decreases), and each recorded line still holds the heading it names"
