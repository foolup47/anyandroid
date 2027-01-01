#!/usr/bin/env bash
# What the builder classified while it ran, set against the forms it publishes (docs/DECISIONS.md entry 747).
#
# Why this row replaced the coverage row: that row said "109 covered form(s), every one exercised by a committed case", and
# it said it from a byte scan - it parsed COVERED out of the source and matched the table's mask and value against every
# 4-byte window in the committed case files. Three things were wrong with that, and each one is why this row asks the
# builder instead of reading bytes:
#
#   * it was a second implementation of the table's predicate, so it agreed with the builder by construction and could not
#     fail for the reason it named;
#   * `covered_form`, the function it mirrored, is `#[cfg(test)]` and has no caller in the dispatch at all - the shipped
#     path is `translate`, called from `build`, and each arm names itself there. The row was re-implementing a predicate
#     the code that runs does not use;
#   * "present in the file" is not "executed": a word can sit in a case and never be fed to the builder, because the block
#     ends at a refusal first or because the corpus is never driven through the builder at all.
#
# So the builder records its own answer - one bit per COVERED row, set at the point the arm names itself, behind the
# off-by-default `form-census` feature - and this row compares that to COVERED. What it asserts is what it measures: no
# name the builder classified is outside COVERED, and the census is not empty. What it does not assert, and says so in its
# own line, is that every covered form has an executed case: 83 of the 109 did not when this row landed, and a row that
# claimed otherwise was the defect this row exists to remove.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
work=$PWD/target/arm64-form-census
mkdir -p "$work"
failures=0
fail() { echo "arm64 form census: FAILED: $1"; failures=$((failures + 1)); }

# The published list, parsed from the source, and the count the code reports. A parser that finds nothing is green, so the
# number it must match comes from the code: the unit test prints `covered forms: N` from COVERED.len().
cargo test -q -p anyandroid-arm64 --lib covered_forms_count -- --nocapture > "$work/count.txt" 2>&1 || {
  sed 's/^/arm64 form census: /' "$work/count.txt"; fail "the count test did not run, so the parsed count has nothing to match"; }
reported=$(sed -n 's/^covered forms: \([0-9]*\)$/\1/p' "$work/count.txt" | head -1)
if [ -z "$reported" ] || [ "$reported" -eq 0 ]; then
  fail "the code did not report a covered-form count, so the parser's count cannot be checked against it"
fi
python3 - crates/arm64/src/block.rs > "$work/covered.txt" <<'PY'
import re, sys
source = open(sys.argv[1]).read()
start = source.index("pub const COVERED")
end = source.index("];", start)
# `\(\s*` rather than `\(`: rustfmt splits a row whose name is long across lines, and a parser that needs the name on the
# same line as the bracket silently drops those rows - it counted 99 of the 101 the builder published (entry 677).
for m in re.finditer(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([A-Z_0-9 |]+),?\s*\)', source[start:end]):
    print(m.group(1))
PY
parsed=$(wc -l < "$work/covered.txt" | tr -d ' ')
if [ "${parsed:-0}" != "$reported" ]; then
  fail "the parser found ${parsed:-0} covered form(s) and the code holds $reported, so this row is comparing against a different list than the builder publishes"
fi

# The census: the builder's own names, recorded where it classifies each word it builds.
cargo build -q -p anyandroid-arm64 --example pair --features form-census > "$work/build.txt" 2>&1 || {
  sed 's/^/arm64 form census: /' "$work/build.txt"; fail "the census build did not run, so nothing was measured"; }
pair=./target/debug/examples/pair

# compare <classified names file> <label>: prints the census line and the names with no executed case, and returns non-zero
# when a classified name is outside COVERED or nothing was classified at all.
compare() {
  python3 - "$work/covered.txt" "$1" "$2" <<'PY'
import sys
covered = [l.strip() for l in open(sys.argv[1]) if l.strip()]
classified = [l.strip() for l in open(sys.argv[2]) if l.strip()]
label = sys.argv[3]
missing = [n for n in covered if n not in classified]
extra = [n for n in classified if n not in covered]
bad = 0
if not classified:
    print("arm64 form census: FAILED: %s classified no form at all, so this row measured nothing" % label)
    bad = 1
if extra:
    print("arm64 form census: FAILED: %s classified %s and COVERED publishes no such form" % (label, ", ".join(extra)))
    bad = 1
print("arm64 form census: %d of %d covered form(s) classified by the builder, %s" % (len(covered) - len(missing), len(covered), label))
if missing:
    # A block, not a sentence: a reader who stops at the summary line still sees how large the gap is, and the names are
    # the ones a case would have to be written for.
    print("arm64 form census: %d covered form(s) have no executed case in these corpora:" % len(missing))
    for n in missing:
        print("arm64 form census:   no executed case: %s" % n)
sys.exit(1 if bad else 0)
PY
}

# Every corpus, listed rather than globbed, and the census taken over all of them: a corpus that contributes nothing is
# still listed, because the line that says how many were driven is the one a reader uses to judge the number beside it.
dirs=()
while IFS= read -r d; do dirs+=("$d"); done < <(ls -d fixtures/arm64/*/prebuilt 2>/dev/null | sort)
listed=${#dirs[@]}
echo "arm64 form census: $listed corpus/corpora listed from fixtures/arm64/*/prebuilt"
: > "$work/classified.raw"
driven=0
for d in "${dirs[@]}"; do
  [ -f "$d/cases.text" ] && [ -f "$d/cases.syms" ] || continue
  driven=$((driven + 1))
  # `|| true`: pair exits non-zero when a corpus carries a refusal, which is a fact about that corpus and not a failure of
  # this row - under `pipefail` it would otherwise kill the drive on the first corpus that refuses a form.
  { "$pair" "$d/cases.text" 0x0 "$d/cases.syms" 2>&1 || true; } \
    | sed -n 's/^pair form census: [0-9]* //p' | tr ' ' '\n' | sed '/^$/d' >> "$work/classified.raw"
done
if [ "$driven" -eq 0 ]; then
  fail "no corpus was driven, so the census is over nothing"
fi
# Every word the builder translated must be matched by some COVERED mask. The census above compares names, and a name is
# published by the arm whether or not its mask reaches the word: a mask narrower than its arm leaves translated words
# unnamed and the worklist counts them as unclaimed (docs/DECISIONS.md entries 923 and 924).
unnamed_total=0
for d in "${dirs[@]}"; do
  [ -f "$d/cases.text" ] && [ -f "$d/cases.syms" ] || continue
  n=$({ "$pair" "$d/cases.text" 0x0 "$d/cases.syms" 2>&1 || true; } \
    | sed -n 's/^pair form census unnamed: //p' | tail -1)
  unnamed_total=$((unnamed_total + ${n:-0}))
done
echo "arm64 form census: $unnamed_total translated word(s) matched no COVERED mask across the driven corpora"
if [ "$unnamed_total" -ne 0 ]; then
  fail "$unnamed_total translated word(s) are named by no COVERED mask, so a mask is narrower than its arm"
fi
sort -u "$work/classified.raw" > "$work/classified.txt"
echo "arm64 form census: $driven corpus/corpora driven through the builder, $(wc -l < "$work/classified.txt" | tr -d ' ') form(s) classified"
if ! compare "$work/classified.txt" "across all $driven driven corpus/corpora"; then
  fail "the census disagrees with the list the builder publishes"
fi

# The refusals, driven rather than assumed.
# 1. The comparison reds when a form loses its executed case: run it over one corpus alone, and the names that corpus does
#    not classify must appear as missing, one of them named here.
one=${dirs[0]}
{ "$pair" "$one/cases.text" 0x0 "$one/cases.syms" 2>&1 || true; } \
  | sed -n 's/^pair form census: [0-9]* //p' | tr ' ' '\n' | sed '/^$/d' | sort -u > "$work/one.txt"
if [ ! -s "$work/one.txt" ]; then
  fail "the single-corpus drive classified nothing, so the refusal below would pass for the wrong reason"
else
  # A missing executed case is reported rather than failed - the whole point of the row is that most covered forms have
  # none - so the refusal here is the other way round: one corpus alone must report as missing a form that the full drive
  # did classify, or the comparison is not reading what ran.
  if ! compare "$work/one.txt" "over $(basename "$(dirname "$one")") alone" > "$work/one-out.txt" 2>&1; then
    fail "the single-corpus drive reddened for a reason other than a missing executed case"
  else
    lost=""
    while IFS= read -r n; do
      if grep -qx "$n" "$work/classified.txt"; then lost=$n; break; fi
    done < <(sed -n 's/^arm64 form census:   no executed case: //p' "$work/one-out.txt")
    if [ -z "$lost" ]; then
      fail "one corpus alone reported no form as missing that the full drive classified, so the comparison is not reading what ran"
    else
      echo "arm64 form census: one corpus alone reports $lost as having no executed case, though the full drive classified it"
    fi
  fi
fi
# 2. A classified name the table does not publish is refused by name: the check that keeps an arm from naming a form into
#    the census that COVERED has no row for.
{ cat "$work/classified.txt"; echo "not_a_covered_form"; } > "$work/doctored.txt"
if compare "$work/doctored.txt" "over a doctored census" > "$work/doctored-out.txt" 2>&1; then
  fail "a census carrying a name COVERED does not publish was accepted, so this row does not check what it says"
elif ! grep -q 'not_a_covered_form' "$work/doctored-out.txt"; then
  fail "the doctored census reddened without naming not_a_covered_form, so the refusal is not the one it claims"
else
  echo "arm64 form census: a classified name outside COVERED is refused by name"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 form census: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 form census: the builder's own census is inside the list it publishes, and the gap is counted above"
