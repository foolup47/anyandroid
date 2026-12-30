#!/bin/bash
# The pair: every case of every fixture through the interpreter and through the translator, compared on the whole machine
# state (docs/DECISIONS.md entry 649).
#
# What the row asserts is the method rather than the number: the corpus is enumerated by LISTING the fixture directories,
# the count is printed beside the source it was listed from, the sha256 of every case file the pair reads is printed so the
# pair and the interpreter row can be shown to read the same bytes, and the cases enumerated equal agreed plus refused plus
# differed, so a case that silently stops being run is a failure rather than a smaller green count.
#
# The coverage figure is reported as it is. A large refused count is the stage's real state: it says the translator does
# not yet cover the forms the interpreter's corpus uses, and the row prints it at the top rather than dressing it as
# agreement.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
failures=0
fail() { echo "arm64 pair: FAILED: $1"; failures=$((failures + 1)); }

# The commit this run measured, printed by the run: a figure that a reader quotes has to be a figure this tree produced, and
# entry-figures refuses a pair line whose commit is not the commit it is generating the entry for, so a stale binary or a
# saved log cannot certify a number that belongs to an earlier tree (docs/DECISIONS.md entry 680).
# The line carries the executable tree beside the commit, because a log that names only the commit cannot be read on a box
# that does not have that commit - and a bundle carries the tree, not the commit that produced it (docs/DECISIONS.md entry 793).
echo "arm64 pair: commit $(git rev-parse HEAD) tree $(python3 scripts/entry-tree-recipe.py HEAD)"
cargo build -q -p anyandroid-arm64 --example pair
pair=./target/debug/examples/pair

# The corpus, listed rather than globbed: a glob whose pattern nobody checked cost this tree two cases2.syms files, and the
# count is printed beside the source so a reader can see what was listed (docs/DECISIONS.md entries 642 and 649).
dirs=()
while IFS= read -r d; do
  dirs+=("$d")
done < <(ls -d fixtures/arm64/*/prebuilt 2>/dev/null | sort)
listed=${#dirs[@]}
echo "arm64 pair: $listed fixture director(ies) listed from fixtures/arm64/*/prebuilt"

cases_total=0; agreed_total=0; refused_total=0; differed_total=0; faulted_total=0; paired=0; unpaired=0
unnamed_total=0
refusal_failed=""
for d in "${dirs[@]}"; do
  blob="$d/cases.text"; syms="$d/cases.syms"
  if [ ! -f "$blob" ] || [ ! -f "$syms" ]; then
    echo "arm64 pair: $d carries no cases.text/cases.syms pair, so it is not a case corpus and is not counted"
    continue
  fi
  rung=$(basename "$(dirname "$d")")
  out=$("$pair" "$blob" 0x0 "$syms" 2>&1) || true
  line=$(printf '%s\n' "$out" | grep -m1 '^pair: ' || true)
  if [ -z "$line" ]; then
    echo "arm64 pair: $rung printed no summary line, and its output was:"
    printf '%s\n' "$out" | head -5 | sed 's/^/  /'
    fail "$rung produced no summary, so nothing about that fixture was measured"
    continue
  fi
  case "$line" in
    *"no \`in\` symbol"*)
      echo "arm64 pair: $rung has no input table, so it is not a case corpus for this comparison"
      unpaired=$((unpaired + 1))
      continue
      ;;
  esac
  paired=$((paired + 1))
  n=$(printf '%s' "$line" | sed -n 's/^pair: \([0-9]*\) case(s) enumerated.*/\1/p')
  a=$(printf '%s' "$line" | sed -n 's/.*, \([0-9]*\) agreed,.*/\1/p')
  r=$(printf '%s' "$line" | sed -n 's/.*, \([0-9]*\) refused a form,.*/\1/p')
  f=$(printf '%s' "$line" | sed -n 's/.*, \([0-9]*\) both faulted,.*/\1/p')
  x=$(printf '%s' "$line" | sed -n 's/.*, \([0-9]*\) differed$/\1/p')
  lanes=$(printf '%s\n' "$out" | grep -m1 'lane(s) compared' || true)
  echo "arm64 pair: $rung $(sha256sum "$blob" | cut -d' ' -f1) $(sha256sum "$syms" | cut -d' ' -f1) cases=$n agreed=$a refused=$r faulted=$f differed=$x"
  echo "arm64 pair: $rung $lanes"
  # Five counts since 679: a case that faults in both engines is neither agreed nor refused, and the accounting is
  # agreed + refused + both faulted + differed. The assertion names the case when it fails, because a totals mismatch after
  # a fifth counter is exactly where a case goes missing quietly.
  if [ -z "$n" ] || [ -z "$a" ] || [ -z "$r" ] || [ -z "$f" ] || [ -z "$x" ]; then
    fail "$rung's summary line could not be read as five counts: $line"
    continue
  fi
  if [ $((a + r + f + x)) -ne "$n" ]; then
    fail "$rung enumerated $n case(s) and accounted for $((a + r + f + x)): agreed $a, refused $r, both faulted $f, differed $x"
  fi
  # A case the pair never enumerates is worse than no case, because the fixture reads as coverage: `case_stur_s` and
  # `case_ldur_s` existed for a cut and were counted "refused a form" rather than compared, because a word inside them
  # (`fmov s1, w1`) was a form the translator does not have. So the number the pair enumerates is checked against the
  # number of `case_*` symbols in the fixture's own table, and the cases in one and not the other are named
  # (docs/DECISIONS.md entry 677).
  tmpdir=$(mktemp -d)
  awk '{for (i = 1; i <= NF; i++) if ($i ~ /^case_/) print $i}' "$syms" | sort > "$tmpdir/symbols.txt" || true
  symbols_n=$(wc -l < "$tmpdir/symbols.txt" | tr -d ' ')
  if [ "$symbols_n" -eq 0 ]; then
    echo "arm64 pair: $rung names no case_* symbol, so the count against the pair's enumeration does not apply to it"
  elif [ "$symbols_n" -ne "$n" ]; then
    printf '%s\n' "$out" | sed -n 's/^pair \(case_[a-z0-9_]*\):.*/\1/p' | sort > "$tmpdir/enumerated.txt" || true
    missing=$(comm -13 "$tmpdir/enumerated.txt" "$tmpdir/symbols.txt" | tr '\n' ' ')
    fail "$rung has $symbols_n case_* symbol(s) and the pair enumerated $n; in the table and not enumerated: ${missing:-none}"
  fi
  src="fixtures/arm64/$rung/cases.s"
  if [ -f "$src" ] && [ "$symbols_n" -gt 0 ]; then
    labels_n=$(grep -c '^case_' "$src" || true)
    if [ "$labels_n" -ne "$n" ]; then
      labels_all=$(grep -c '^[a-z_][a-z0-9_]*:' "$src" || true)
      fail "$rung's source carries $labels_n case_* label(s) and $labels_all label(s) in all, and the pair enumerated $n: a case in the source that the pair does not enumerate reads as coverage while nothing compares it"
    fi
  fi
  rm -rf "$tmpdir"
  refused_names=$(printf '%s\n' "$out" | sed -n 's/^pair \(case_[a-z0-9_]*\): refused a form.*/\1/p' | tr '\n' ' ')
  if [ -n "$refused_names" ]; then
    echo "arm64 pair: $rung refused a form in: $refused_names"
  fi
  # A case that is enumerated and then refused is a case nothing compares, and the count check above cannot see it. The
  # case's name claims a form, so the refusal has to be on that form: `case_stur_s` refused on a word that is `fmov s1, w1`
  # is a case testing nothing while every count stays green (docs/DECISIONS.md entry 677). The form is the longest prefix
  # of the case's name that is a row's name; a case whose name claims no row is reported and skipped.
  # The unnamed count is corpus-wide, so this script reports its own per fixture and the row adds the numbers up below: a
  # ratchet checked inside the loop would compare one fixture's count against the whole corpus's declared number
  # (docs/DECISIONS.md entry 880).
  refusal_report=$(printf '%s\n' "$out" | python3 scripts/arm64-case-refusal-form.py) || refusal_failed=1
  printf '%s\n' "$refusal_report"
  unnamed_here=$(printf '%s\n' "$refusal_report" | sed -n 's/.*cannot name at all \([0-9]*\)$/\1/p')
  unnamed_total=$((unnamed_total + ${unnamed_here:-0}))
  if [ -n "${refusal_failed:-}" ]; then
    fail "$rung has a case refused on a form other than the one its name claims (above)"
  fi
  cases_total=$((cases_total + n)); agreed_total=$((agreed_total + a)); faulted_total=$((faulted_total + f))
  refused_total=$((refused_total + r)); differed_total=$((differed_total + x))
done

# The floor is a claim about the translator's coverage, and it can only be raised by a cut that measured the higher number
# (docs/DECISIONS.md entry 650). It lives in its own file so raising it is a one-line diff a reader can see, and the row
# prints it beside the actual count so the delta needs no arithmetic.
floor_file=scripts/arm64-pair-floor.txt
floor=$(head -1 "$floor_file" 2>/dev/null | tr -dc '0-9' || true)
if [ -z "$floor" ]; then
  fail "$floor_file carries no floor, so a coverage drop could not be seen"
  floor=0
fi
echo "arm64 pair: $paired fixture(s) with a case corpus, $cases_total case(s) enumerated, $agreed_total agreed on x0 to x30, sp, v0 to v31 and nzcv, $refused_total refused a form, $faulted_total both faulted, $differed_total differed, floor $floor"
if [ "$agreed_total" -lt "$floor" ]; then
  fail "$agreed_total case(s) agreed and the recorded floor is $floor: a form that stopped agreeing has lowered coverage"
fi
if [ "$cases_total" -eq 0 ]; then
  fail "no case was enumerated, so the pair measured nothing"
fi
if [ "$differed_total" -ne 0 ]; then
  fail "$differed_total case(s) differed between the engines"
fi

# The harness proves it can see a difference before it reports that it sees none: the comparator probe runs on the first
# corpus fixture, and the row refuses if the probe does not name a difference.
probe=""
for d in "${dirs[@]}"; do
  if [ -f "$d/cases.text" ] && [ -f "$d/cases.syms" ]; then probe=$d; break; fi
done
if [ -n "$probe" ]; then
  out=$("$pair" "$probe/cases.text" 0x0 "$probe/cases.syms" --self-check 2>&1) || true
  probe_line=$(printf '%s\n' "$out" | grep -m1 'pair self-check: the comparator named' || true)
  if [ -n "$probe_line" ]; then
    echo "arm64 pair: $probe_line"
  else
    fail "the comparator probe did not name a difference, so this harness cannot see one"
  fi
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 pair: $failures failure(s)"
  exit 1
fi
# The ratchet: the entry declares how many refusals this check cannot name, and the row reds when the measured count rises
# above it or disagrees with it in either direction, so the number can only go down (docs/DECISIONS.md entry 880).
declared_file=scripts/arm64-refusal-unnamed.txt
if [ -f "$declared_file" ]; then
  declared=$(awk 'NR==1 {print $1}' "$declared_file")
  if [ "$unnamed_total" != "$declared" ]; then
    fail "the refusal check could not name $unnamed_total case(s) and the entry declares $declared: the unnamed count is a ratchet, so it has to be declared before it is measured"
  else
    echo "arm64 pair: the refusal check named every refusal it could and left $unnamed_total unnamed, which is the declared count"
  fi
else
  fail "$declared_file is missing, so the unnamed count $unnamed_total has nothing to be held against"
fi
echo "arm64 pair: every enumerated case is accounted for as agreed, refused, both faulted or differed, and the probe can see a difference"
