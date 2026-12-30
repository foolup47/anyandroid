#!/usr/bin/env bash
# The refusal census, checked against the row it counts.
#
#   scripts/row-arm64-refusal-census.sh
#
# The census decides which family is worth writing next, so it has to be reproducible and it has to agree with the row it
# reads. This runs it and requires four things: that it exits clean, that it prints its own sum and the pair row's own total
# on the same line, that the two are equal, and that the family totals it printed add up to that same number. The last one
# is not redundant: a census that silently read no mnemonics would still print a total and still agree with the pair row,
# because the total comes from the refused-case lists rather than from the classification, so the family sum is what proves
# the classification ran (docs/DECISIONS.md entry 892).
set -Eeuo pipefail
cd "$(dirname "$0")/.."
case "$(uname -s 2>/dev/null || echo unknown)" in
  Linux) ;;
  *)
    echo "refusal census: skipped, the pair row it reads is the Linux rows' and this host is $(uname -s 2>/dev/null || echo unknown)"
    exit 0
    ;;
esac
set +e
out=$(python3 scripts/arm64-refusal-census.py 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/refusal census: /'
problems=0
if [ "$rc" -ne 0 ]; then
  echo "refusal census: FAILED: the census exited $rc, so its own cross-check did not agree"
  problems=$((problems + 1))
fi
line=$(printf '%s\n' "$out" | grep -F 'refused case(s) over' || true)
mine=$(printf '%s\n' "$line" | sed -n 's/^census: \([0-9]*\) refused case(s).*/\1/p')
theirs=$(printf '%s\n' "$line" | sed -n 's/.*the pair row.s own total is \([0-9]*\).*/\1/p')
if [ -z "$mine" ] || [ -z "$theirs" ]; then
  echo "refusal census: FAILED: the census did not print its own sum and the pair row's total on one line, so nothing here can be compared"
  problems=$((problems + 1))
elif [ "$mine" != "$theirs" ]; then
  echo "refusal census: FAILED: the census counts $mine and the pair row counts $theirs"
  problems=$((problems + 1))
else
  echo "refusal census: ok: the census and the pair row both count $mine refused case(s)"
fi
fam=$(printf '%s\n' "$out" | sed -n 's/^census: family .*: \([0-9]*\) case(s)$/\1/p' | awk '{s+=$1} END {print s+0}')
if [ "$fam" = "$mine" ]; then
  echo "refusal census: ok: the family totals add up to $fam, so the classification ran over every refused case"
else
  echo "refusal census: FAILED: the family totals add up to $fam and the census counts $mine, so some refused case has no family"
  problems=$((problems + 1))
fi
if grep -q 'unclassified' <<<"$out"; then
  echo "refusal census: FAILED: the census named a mnemonic with no family, so the table is missing a name:"
  printf '%s\n' "$out" | grep 'unclassified' | head -4 | sed 's/^/  /'
  problems=$((problems + 1))
else
  echo "refusal census: ok: every refused case's mnemonic has a family in the table"
fi
if [ "$problems" -eq 0 ]; then
  echo "refusal census: verdict - the census is reproducible, it agrees with the pair row, and its families cover every refusal"
  exit 0
fi
echo "refusal census: verdict - $problems check(s) failed"
exit 1
