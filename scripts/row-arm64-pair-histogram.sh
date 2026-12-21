#!/bin/bash
# The histogram of the pair's refusals: for every case the corpus enumerates, the forms the translator refuses along the
# path the interpreter takes, counted as a first refusal (what a fix unblocks now) and as a refusal anywhere in the case
# (what it unblocks once the earlier ones are gone) (docs/DECISIONS.md entry 652).
#
# What this row asserts is that the instrument measures the corpus the pair measures: the same fixture directories, the
# same case count, and a refusal count that equals the pair's own refused count case for case. A histogram that drifts
# from the pair would rank work that is not the work.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
failures=0
fail() { echo "arm64 pair histogram: FAILED: $1"; failures=$((failures + 1)); }

cargo build -q -p anyandroid-arm64 --example pair_histogram
cargo build -q -p anyandroid-arm64 --example pair
hist=./target/debug/examples/pair_histogram
pair=./target/debug/examples/pair

# The instrument has to be able to say "accepted" as well as "refused", or every instruction would count as a refusal.
if ! "$hist" --self-check; then
  fail "the self-check did not pass, so the counts below measure the tool rather than the corpus"
fi

# The corpus, listed rather than globbed, exactly as the pair row lists it.
dirs=()
while IFS= read -r d; do
  dirs+=("$d")
done < <(ls -d fixtures/arm64/*/prebuilt 2>/dev/null | sort)
echo "arm64 pair histogram: ${#dirs[@]} fixture director(ies) listed from fixtures/arm64/*/prebuilt"

# The pair's own counts, so the histogram can be held against them.
pair_cases=0; pair_agreed=0; pair_refused=0; pair_differed=0; pair_faulted=0; paired=0
for d in "${dirs[@]}"; do
  [ -f "$d/cases.text" ] && [ -f "$d/cases.syms" ] || continue
  out=$("$pair" "$d/cases.text" 0x0 "$d/cases.syms" 2>&1) || true
  line=$(printf '%s\n' "$out" | grep -m1 '^pair: ' || true)
  [ -n "$line" ] || continue
  case "$line" in
    *"no \`in\` symbol"*) continue ;;
  esac
  n=$(printf '%s' "$line" | sed -n 's/^pair: \([0-9]*\) case(s) enumerated.*/\1/p')
  a=$(printf '%s' "$line" | sed -n 's/.*, \([0-9]*\) agreed,.*/\1/p')
  r=$(printf '%s' "$line" | sed -n 's/.* \([0-9]*\) refused a form,.*/\1/p')
  f=$(printf '%s' "$line" | sed -n 's/.* \([0-9]*\) both faulted,.*/\1/p')
  x=$(printf '%s' "$line" | sed -n 's/.* \([0-9]*\) differed$/\1/p')
  [ -n "$n" ] && [ -n "$a" ] && [ -n "$r" ] && [ -n "$x" ] || { fail "$d printed a pair line this row cannot read: $line"; continue; }
  paired=$((paired + 1))
  pair_cases=$((pair_cases + n)); pair_agreed=$((pair_agreed + a))
  pair_refused=$((pair_refused + r)); pair_differed=$((pair_differed + x)); pair_faulted=$((pair_faulted + ${f:-0}))
done
echo "arm64 pair histogram: the pair counted $pair_cases case(s) over $paired fixture(s): $pair_agreed agreed, $pair_refused refused a form, $pair_faulted both faulted, $pair_differed differed"

# The histogram, over the same directories the pair counted: a directory without a cases pair is not a corpus, and the
# histogram is given the list rather than left to discover it, so the two instruments cannot disagree about the set.
case_dirs=()
for d in "${dirs[@]}"; do
  [ -f "$d/cases.text" ] && [ -f "$d/cases.syms" ] && case_dirs+=("$d")
done
echo "arm64 pair histogram: ${#case_dirs[@]} of ${#dirs[@]} director(ies) carry a cases pair, and those are the ones counted"
hist_out=$("$hist" --dirs "${case_dirs[@]}" 2>&1) || fail "the histogram exited non-zero"
printf '%s\n' "$hist_out" | grep -E '^(form 0x|pair_histogram: [0-9]+ fixture)' || true
total_line=$(printf '%s\n' "$hist_out" | grep -m1 '^pair_histogram: [0-9]* fixture director(ies)' || true)
[ -n "$total_line" ] || fail "the histogram printed no total line"
h_cases=$(printf '%s' "$total_line" | sed -n 's/.* \([0-9]*\) case(s) in all.*/\1/p')
h_refused=$(printf '%s' "$total_line" | sed -n 's/.* \([0-9]*\) with a first refusal,.*/\1/p')
h_clean=$(printf '%s' "$total_line" | sed -n 's/.* \([0-9]*\) with none,.*/\1/p')
sum_first=$(printf '%s\n' "$hist_out" | sed -n 's/^pair_histogram: [0-9]* distinct encoding(s) refused, \([0-9]*\) first-refusal count(s) in all,.*/\1/p')

if [ "${h_cases:-x}" = "$pair_cases" ]; then
  echo "arm64 pair histogram: the histogram enumerated the same $h_cases case(s) the pair did: ok"
else
  fail "the histogram enumerated ${h_cases:-nothing} case(s) and the pair counted $pair_cases"
fi
if [ "${h_refused:-x}" = "$pair_refused" ]; then
  echo "arm64 pair histogram: $h_refused case(s) carry a first refusal, the pair's refused count: ok"
else
  fail "the histogram found ${h_refused:-nothing} case(s) with a first refusal and the pair refused $pair_refused"
fi
# A case that faults in both engines carries no refusal either, so the no-refusal count is the agreed cases plus the faulted
# ones since 679 (docs/DECISIONS.md entry 679).
if [ "${h_clean:-x}" = "$((pair_agreed + pair_faulted))" ]; then
  echo "arm64 pair histogram: $h_clean case(s) carry no refusal, the pair's agreed and both-faulted counts: ok"
else
  fail "the histogram found ${h_clean:-nothing} case(s) with no refusal and the pair agreed on $pair_agreed plus $pair_faulted both faulted"
fi
if [ "${sum_first:-x}" = "${h_refused:-y}" ]; then
  echo "arm64 pair histogram: the first-refusal counts sum to $sum_first, one per case that has one: ok"
else
  fail "the first-refusal counts sum to ${sum_first:-nothing} and ${h_refused:-nothing} case(s) carry a first refusal"
fi
if [ "${pair_differed:-x}" = "0" ]; then
  echo "arm64 pair histogram: the pair differed on no case, so a refusal count is not hiding a difference: ok"
else
  fail "the pair differed on ${pair_differed:-nothing} case(s), and the histogram does not measure differences"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The cover curve: the shortest list of families that gets a share of the corpus to agree (docs/DECISIONS.md entry 655).
# The histogram already knows every form each case refuses along its path; this reads those sets, groups them by the
# encoding class alone - bit 31 and bits 28:25 - and greedily picks the family that leaves the fewest cases refused. No
# disassembler is needed for that, so this runs on any host; the mnemonic names are decoration the script adds when it
# finds one.
PAIR_HISTOGRAM_CASE_FORMS=1 "$hist" --dirs "${case_dirs[@]}" > "$work/forms.txt" 2>&1 || fail "the histogram did not print the per-case form sets"
if ! python3 scripts/arm64-set-cover.py "$work/forms.txt" > "$work/curve.txt" 2>&1; then
  # A failing tool whose message is captured into a file nobody prints is how a row reports an exit status and nothing
  # else; the file is printed here so the log carries the reason (docs/DECISIONS.md entry 655).
  echo "arm64 pair histogram: the set-cover pass failed, and its output was:"
  sed 's/^/  /' "$work/curve.txt"
  fail "the set-cover pass exited non-zero"
fi
grep -E '^arm64 set cover: (forms|families):' "$work/curve.txt" | sed 's/^/arm64 pair histogram: /' || true
curve_cases=$(sed -n 's/^arm64 set cover: \([0-9]*\) case(s), .*/\1/p' "$work/curve.txt" | head -1)
if [ "${curve_cases:-x}" = "${h_cases:-y}" ]; then
  echo "arm64 pair histogram: the set-cover pass read the same $curve_cases case(s) the histogram enumerated: ok"
else
  fail "the set-cover pass read ${curve_cases:-nothing} case(s) and the histogram enumerated ${h_cases:-nothing}"
fi
all_agree=$(grep -c '^arm64 set cover: families: 100% of the corpus needs ' "$work/curve.txt" || true)
form_agree=$(grep -c '^arm64 set cover: forms: 100% of the corpus needs ' "$work/curve.txt" || true)
if [ "${form_agree:-0}" -ge 1 ]; then
  echo "arm64 pair histogram: the greedy order over encodings covers the whole corpus too: ok"
else
  fail "the set-cover pass printed no encoding-level 100% line"
fi
if [ "${all_agree:-0}" -ge 1 ]; then
  echo "arm64 pair histogram: the greedy family order covers the whole corpus: ok"
else
  fail "the set-cover pass printed no 100% line, so the curve did not close"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 pair histogram: verdict - $failures failure(s)"
  exit 1
fi
echo "arm64 pair histogram: verdict - the histogram measures the pair's own corpus, and its refusals are ranked against it"
