#!/bin/bash
# Are the decision entries numbered once each, in order?
#
# A duplicate number makes every citation into the record ambiguous, and nothing checked it: two entries numbered 438
# were pushed before anyone noticed, and the citations guard only caught the code comments that cited the number the
# file did not have (docs/DECISIONS.md entry 441). This row reads every heading in the file, requires the numbers to
# increase strictly, and requires any known duplicate to still be exactly where it is recorded - so the exception is
# checked too, and an exception that stops being true fails rather than sitting there.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# The document is the argument when one is given, so this row can be run against a modified copy: that is how the
# failure it is supposed to catch is tested rather than assumed (docs/DECISIONS.md entry 569).
doc=${1:-docs/DECISIONS.md}
failures=0
fail() { echo "entry numbers: FAILED: $1"; failures=$((failures + 1)); }
# The headings that are already pushed and do not increase, recorded by entry number and by how many times each number
# appears: entry 323 sits between 327 and 328, and two entries are numbered 438, which entry 440 documents. Anything else
# is a new defect.
#
# They are NOT recorded by line (docs/DECISIONS.md entry 569). An assertion about a line number is an assertion about
# everything above it, and everything above it changes with every entry: the first version of this row failed on a bundle
# that moved three headings by two lines, which was a correct edit and not a defect. The exceptions are found by their
# text now, and a number that appears a different number of times than recorded is the red - which is stricter than the
# line numbers were, because a third entry numbered 438 fails here even if it lands where the second one used to sit.
known_duplicates="438"
known_duplicate_count=2
# 781 was cut before 790 and landed after it: the A3 track's cut went to main first, so the document's newest
# heading is lower than the one above it for the same reason 323 is, and for no other (docs/DECISIONS.md entry 781).
# 782 was cut after 792 landed and before 792 was pushed, so it is the same case one cut later: a number below the one
# above it, recorded here because the document is appended in landing order and not in numeric order
# (docs/DECISIONS.md entry 782).
known_decreases="323 781 782"
headings=$(grep -n '^## [0-9][0-9]*\.' "$doc" | sed 's/^\([0-9]*\):## \([0-9]*\)\..*/\2:\1/')
count=$(printf '%s\n' "$headings" | wc -l)
# Two different defects, counted separately: a number used twice (both of its lines are named, so the pair is visible)
# and a heading whose number is lower than the one before it.
duplicates=$(printf '%s\n' $headings | cut -d: -f1 | sort | uniq -d | LC_ALL=C sort | paste -sd' ' -)
previous=""
decreases=""
for heading in $headings; do
  number=${heading%%:*}
  if [ -n "$previous" ] && [ "$number" -lt "$previous" ]; then
    decreases="${decreases:+$decreases }$number"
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
# Found by text, not by position: how many headings carry each recorded number, and where they are, printed as detail.
for number in $known_duplicates; do
  seen=$(grep -c "^## ${number}\." "$doc" || true)
  if [ "$seen" -ne "$known_duplicate_count" ]; then
    fail "entry $number is recorded as appearing $known_duplicate_count time(s) and appears $seen time(s) in $doc"
  fi
done
for number in $known_decreases; do
  seen=$(grep -c "^## ${number}\." "$doc" || true)
  if [ "$seen" -ne 1 ]; then
    fail "the recorded out-of-order entry $number appears $seen time(s) in $doc, and it has to appear exactly once"
  fi
done
where=$(for number in $known_duplicates $known_decreases; do
  grep -n "^## ${number}\." "$doc" | cut -d: -f1 | sed "s/^/$number at line /"
done | paste -sd'; ' -)
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "entry numbers: $count heading(s) read, no number used twice except the recorded pair ($known_duplicates), no heading below the one before it except the recorded one ($known_decreases), and each recorded number still appears the number of times recorded ($where) - found by text, so a line added anywhere above them does not fail this row"
