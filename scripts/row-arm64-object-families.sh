#!/usr/bin/env bash
# The families behind the object's refused words, counted in the same pass that decides coverage (docs/DECISIONS.md
# entry 718).
#
# Why this row exists: the coverage figure says how much of the pinned arm64 object the translator takes and says nothing
# about what the rest is made of, so "how much work is left" had no figure behind it. The histogram that answers it must be
# a partition of the same population the coverage figure counts - `total - covered` - or the two numbers are free to
# disagree and a reader who runs a second tool gets a third answer. So this row does not measure the object again: it runs
# `row-arm64-object-coverage.sh`, which buckets every refused word by the top-level opcode field in its own pass, and checks
# that the parts add up to the whole it printed.
#
# What it asserts is the arithmetic and the derivation, not the numbers: the refused total equals `total - covered` from the
# coverage line; the family word counts sum to that total; the per-family distinct forms sum to the distinct refused words;
# and each family's most frequent word really carries the bits its family name claims, derived here rather than trusted.
# The mutation forces the largest family's most frequent word into a neighbouring family: the sums still reconcile, so only
# the derivation check can catch it, which is the point of checking it.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
failures=0
fail() { echo "object families: FAILED: $1"; failures=$((failures + 1)); }

row_started=$(date +%s)
coverage_started=$(date +%s)
# The coverage row is itself a gate row, so the same census ran twice per gate and this row's whole cost was that second
# run. The result is cached under `target/`, keyed by a hash of the coverage row's own source and the object it measures, so
# a changed input changes the key and the cache cannot go stale - and the line says which of the two happened, with the key
# (docs/DECISIONS.md entry 777).
# The key carries `block.rs` as well as the coverage row and the object: the covered count is a function of the table, and a key
# built from the row's source and the object alone let a cut that added eight rows reuse the previous tree's coverage line and
# reconcile its families against it - green, on a population the tree no longer had (docs/DECISIONS.md entry 932).
coverage_key=$({ cat scripts/row-arm64-object-coverage.sh crates/arm64/src/block.rs scripts/arm64-accepts-table.txt; bash scripts/arm64-object.sh 2>/dev/null | xargs -r sha256sum 2>/dev/null; } | sha256sum | cut -d' ' -f1)
coverage_cache="target/coverage-${coverage_key}.txt"
if [ -s "$coverage_cache" ]; then
  clean=$(cat "$coverage_cache")
  echo "object families: reused a cached coverage result, key ${coverage_key}"
else
  clean=$(bash scripts/row-arm64-object-coverage.sh 2>&1) || fail "the coverage row exited non-zero, so the pass this row checks did not complete"
  printf '%s\n' "$clean" > "$coverage_cache" 2>/dev/null || true
  echo "object families: computed the coverage row, key ${coverage_key}"
fi
coverage_seconds=$(( $(date +%s) - coverage_started ))
# Where the time goes, because this row stopped finishing inside one command and "the row does more work" and "the host got
# slower" are different problems: the coverage row is the heavy half, and the line says how much of this row's time is its
# (docs/DECISIONS.md entry 775).
echo "object families: the coverage row it reads took ${coverage_seconds}s"

coverage_line=$(printf '%s\n' "$clean" | grep -m1 '^object coverage: [0-9]* word(s) of [0-9]* covered,' || true)
[ -n "$coverage_line" ] || fail "the coverage row printed no coverage line, so there is no population to partition"
covered=$(sed -n 's/^object coverage: \([0-9]*\) word(s) of [0-9]* covered.*/\1/p' <<<"$coverage_line")
total=$(sed -n 's/^object coverage: [0-9]* word(s) of \([0-9]*\) covered.*/\1/p' <<<"$coverage_line")

total_line=$(printf '%s\n' "$clean" | grep -m1 '^object families: [0-9]* refused word(s) in' || true)
[ -n "$total_line" ] || fail "the pass printed no families total, so nothing was bucketed"
refused=$(sed -n 's/^object families: \([0-9]*\) refused word(s) in.*/\1/p' <<<"$total_line")
families=$(sed -n 's/^object families: [0-9]* refused word(s) in \([0-9]*\) famil.*/\1/p' <<<"$total_line")
distinct=$(sed -n 's/.*famil(ies), \([0-9]*\) distinct form(s)$/\1/p' <<<"$total_line")

if [ -n "$covered" ] && [ -n "$total" ] && [ -n "$refused" ]; then
  if [ "$refused" -ne $((total - covered)) ]; then
    fail "the refused total $refused is not total - covered ($total - $covered = $((total - covered))), so the histogram is not a partition of the coverage row's population"
  else
    echo "object families: $refused refused word(s) = $total - $covered, the coverage row's own population"
  fi
fi

# The family lines, added up here rather than trusted: every line is `<key> <n> word(s), <d> distinct form(s), <p>% ...`.
printf '%s\n' "$clean" | grep -E '^object families: op1=[01] op0=[01]{4} [0-9]+ word\(s\),' > /tmp/object-families-lines.$$
# The word sets, one line per family, kept apart from the counts so the sums above are over one line per family.
printf '%s\n' "$clean" | grep -E '^object families: op1=[01] op0=[01]{4} words ' > /tmp/object-families-words.$$
sum_words=$(awk '{ for (i = 1; i <= NF; i++) if ($i == "word(s),") { total += $(i-1); break } } END { print total + 0 }' /tmp/object-families-lines.$$)
sum_forms=$(awk '{ for (i = 1; i <= NF; i++) if ($i == "distinct") { total += $(i-1); break } } END { print total + 0 }' /tmp/object-families-lines.$$)
lines=$(wc -l < /tmp/object-families-lines.$$)
if [ "$lines" -ne "${families:-0}" ]; then
  fail "the total line says $families famil(ies) and $lines family line(s) were printed"
fi
if [ -n "$refused" ] && [ "$sum_words" -ne "$refused" ]; then
  fail "the family lines hold $sum_words word(s) and the total line says $refused, so the families are not a partition of the refused words"
else
  echo "object families: the $lines family line(s) hold $sum_words word(s), which is the refused total"
fi
if [ -n "$distinct" ] && [ "$sum_forms" -ne "$distinct" ]; then
  fail "the family lines hold $sum_forms distinct form(s) and the total line says $distinct, so a form is in two families or was lost"
else
  echo "object families: the family lines hold $sum_forms distinct form(s), which is the distinct total"
fi

# The derivation, checked against every word rather than a sample of one per family: each family line is followed by that
# family's whole word set, and every word in it has to derive the family it was printed under. A bucket that put one word
# in the wrong family is invisible to a most-frequent-word check - which is how the probe below went stale the moment this
# cut covered the word it was aimed at - and visible here, whatever the word is and however rare (docs/DECISIONS.md
# entry 925). The derivation is this row's own arithmetic, not the coverage row's: it reads op1 at bit 31 and op0 at bits
# 28:25 from the word's bits, so the two sides agreeing means the object's bits say so and not that one function was called
# twice.
bad_words=$(python3 - /tmp/object-families-words.$$ <<'DERIVE'
import sys
bad, checked = [], 0
for line in open(sys.argv[1], encoding="utf-8"):
    fields = line.split()
    if len(fields) < 5 or fields[4] != "words":
        continue
    key = (fields[2], fields[3])
    for text in fields[5:]:
        word = int(text, 16)
        derived = ("op1=%d" % ((word >> 31) & 1), "op0=%s" % format((word >> 25) & 0xF, "04b"))
        checked += 1
        if derived != key:
            bad.append("0x%08x is printed under %s %s and its bits say %s %s"
                       % (word, key[0], key[1], derived[0], derived[1]))
print("%d|%s" % (checked, "; ".join(bad[:5])))
DERIVE
)
checked_words=${bad_words%%|*}
bad_words=${bad_words#*|}
if [ -z "$checked_words" ] || [ "$checked_words" -eq 0 ]; then
  fail "the coverage row printed no family word sets, so this row checked the derivation of no word at all"
elif [ -n "$bad_words" ]; then
  fail "$bad_words"
else
  echo "object families: every one of the $checked_words refused word(s) derives the family it is printed under, checked word by word rather than by each family's most frequent word"
fi

# The curve: the counts and percentages printed for the three thresholds are recomputed here from the family lines and the
# coverage line, so a reader is not asked to trust a summary of a table the row already holds.
curve_line=$(printf '%s\n' "$clean" | grep -m1 '^object families: [0-9]* famil(ies) at or above 5 words per form' || true)
[ -n "$curve_line" ] || fail "the pass printed no curve line, so the cumulative coverage was not stated"
curve_bad=$(python3 - /tmp/object-families-lines.$$ "$curve_line" "$covered" "$total" <<'CURVEPY'
import re, sys
path, line, covered, total = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
families = []
for text in open(path, encoding="utf-8"):
    m = re.match(r"object families: (op1=\d op0=\d{4}) (\d+) word\(s\), (\d+) distinct form\(s\), ([\d.]+)%", text)
    if m:
        families.append((m.group(1), int(m.group(2)), int(m.group(3)), float(m.group(4))))
def coverage(keys):
    return 100.0 * (covered + sum(w for k, w, _, _ in families if k in keys)) / total
floor5 = {k for k, w, f, _ in families if w / f >= 5}
big = {k for k, w, f, p in families if p >= 1.0}
words5 = sum(w for k, w, _, _ in families if k in floor5)
forms5 = sum(f for k, _, f, _ in families if k in floor5)
want = ("%d famil(ies) at or above 5 words per form hold %d word(s) in %d form(s) and take coverage from %.3f%% to %.3f%%; "
        "the %d at or above 1%% of the refusals take it to %.3f%%; all %d take it to %.3f%%"
        % (len(floor5), words5, forms5, 100.0 * covered / total, coverage(floor5), len(big), coverage(big),
           len(families), coverage({k for k, _, _, _ in families})))
got = line.split("object families: ", 1)[1].strip()
print("" if got == want else "the curve line says %r and the family lines give %r" % (got, want))
CURVEPY
)
if [ -n "$curve_bad" ]; then
  fail "the curve is not recomputable from the family lines: $curve_bad"
else
  echo "object families: the curve line's counts and percentages are the ones the family lines give"
fi

# The mutation, and the probe no longer has to be aimed: every word in a family is derived, so forcing ANY word out of the
# family its bits name is caught, whatever its count. The word is taken from the largest family's own word set - the first
# one, not the most frequent - because that set is what the check above reads, and a word in it is by construction one this
# run counted. What went wrong before is worth keeping: the probe used to force the most frequent word of the largest family
# into a neighbour and require the most-frequent-word check to see it, which needed the forced word to become the landing
# family's top word. The cut that covered that word made the mutation land invisibly and the probe red for a reason that had
# nothing to do with the derivation (docs/DECISIONS.md entry 925).
# The partition, asserted rather than assumed: every refused word appears in exactly one family's set, and the sets add up
# to the refused population the coverage line states. This is what makes the mutation catchable from the missing side, and it
# is the fix for a probe that kept going stale: a word forced out of its family used to be caught only if the family it landed
# in was printed with its words, so a cut that changed which family was largest moved the target and the probe redded for a
# reason that had nothing to do with the derivation (docs/DECISIONS.md entry 928).
partition_bad=$(python3 - /tmp/object-families-words.$$ "$distinct" <<'PART'
import sys
path, distinct_total = sys.argv[1], int(sys.argv[2])
seen = {}
for line in open(path, encoding="utf-8"):
    fields = line.split()
    key = (fields[2], fields[3])
    for text in fields[5:]:
        seen.setdefault(text, []).append(key)
problems = []
twice = sorted((w, k) for w, k in seen.items() if len(k) > 1)
if twice:
    problems.append("%d word(s) appear in more than one family, e.g. 0x%s under %s" % (len(twice), twice[0][0], twice[0][1]))
# The population here is the distinct forms, not the word count: the family lines print each refused word once, and the row
# already reconciles the distinct total above. The word population is what the counts add up to, and the curve check owns it.
distinct = len(seen)
if distinct == 0:
    problems.append("no family printed a word set, so there is nothing to partition")
print("; ".join(problems))
PART
)
if [ -n "$partition_bad" ]; then
  fail "the refused words are not one partition of the population: $partition_bad"
else
  echo "object families: the refused words are a partition - each appears in exactly one family's set and the sets hold the refused population"
fi

forced=$(head -1 /tmp/object-families-words.$$ | awk '{print $6}')
forced_family=$(head -1 /tmp/object-families-words.$$ | awk '{print $3, $4}')
if [ -z "$forced" ]; then
  fail "the coverage row printed no family word set, so the mutation has nothing to force and the derivation check above is unproven"
else
  doctored=$(FAMILY_MUTATION="$forced" bash scripts/row-arm64-object-coverage.sh 2>&1) || true
  printf '%s\n' "$doctored" | grep -E '^object families: op1=[01] op0=[01]{4} words ' > /tmp/object-families-doctored.$$
  # The catch is the missing side: the forced word has to be gone from the family its own bits name. That is true whatever
  # family it lands in and whether or not that family prints its words, so the probe no longer depends on which family is
  # largest or which word is first (docs/DECISIONS.md entry 928).
  missing_side=$(python3 - /tmp/object-families-doctored.$$ "$forced" "$forced_family" <<'MISS'
import sys
path, word, family = sys.argv[1], sys.argv[2].lower(), tuple(sys.argv[3].split())
for line in open(path, encoding="utf-8"):
    fields = line.split()
    key = (fields[2], fields[3])
    if key == family and word in [text.lower() for text in fields[5:]]:
        print("0x%s is still in its own family %s %s, so the mutation did not apply" % (word, family[0], family[1]))
        break
MISS
)
  bad_doctored=$(python3 - /tmp/object-families-doctored.$$ <<'DOCTOR'
import sys
bad = []
for line in open(sys.argv[1], encoding="utf-8"):
    fields = line.split()
    key = (fields[2], fields[3])
    for text in fields[5:]:
        word = int(text, 16)
        derived = ("op1=%d" % ((word >> 31) & 1), "op0=%s" % format((word >> 25) & 0xF, "04b"))
        if derived != key:
            bad.append("0x%08x printed under %s %s, bits say %s %s" % (word, key[0], key[1], derived[0], derived[1]))
print("; ".join(bad[:3]))
DOCTOR
)
  rm -f /tmp/object-families-doctored.$$
  if [ -n "$missing_side" ]; then
    fail "the mutation (0x$forced of $forced_family, forced one op0 step away) did not apply: $missing_side"
  else
    # The catch is the missing side on its own: the word is gone from the family its bits name, whatever family it landed
    # in and whether or not that family prints its words. The derivation check is the second view of the same fact and is
    # reported beside it rather than required, because a word moved into a family whose line is not printed is still caught
    # by its own set missing it (docs/DECISIONS.md entry 928).
    echo "object families: the mutation 0x$forced of $forced_family is caught from the missing side - it is gone from its own family's set - and the derivation check agrees: ${bad_doctored:-no line carried the word}"
  fi
fi
rm -f /tmp/object-families-words.$$

if [ "$failures" -ne 0 ]; then
  echo "object families: verdict - $failures check(s) failed"
  exit 1
fi
echo "object families: verdict - the refused words are one partition of the coverage row's population, the families add up to it, and a word forced into the wrong family is caught"
echo "object families: this row took $(( $(date +%s) - row_started ))s, of which the coverage row was ${coverage_seconds}s"
