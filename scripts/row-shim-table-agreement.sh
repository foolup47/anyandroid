#!/usr/bin/env bash
# The shim's shared object and the shim's Rust table answer the same names (docs/DECISIONS.md entry 495).
#
# The same question is asked twice in this tree. `dlopen` resolves a guest's imports against the shim's shared object, and
# every Linux row that produced a value went through that resolver; this tree's own loader resolves them against
# `shim::table()`. A Linux measurement transfers to the loader - and so to Windows, where there is no `dlopen` to borrow -
# only if the two answer the same names. This row is that comparison, over the census the shim is built for:
#
#   * a name the table answers and the shared object does not is a name that works through the loader and would not work
#     through `dlopen`; the two that do it today are listed with their reasons in `crates/native/shim-table-only.txt`;
#   * a name the shared object answers and the table does not is the gap the loader still has to close; the 256 that do it
#     today are listed in `crates/native/shim-table-gap.txt`, and the row requires the computed set to be that set exactly,
#     so the gap can only change by someone recording it.
#
# The lists are records, not waivers: a name that leaves the gap has to leave the file in the same bundle, and a name that
# joins it has to be added there, which is what makes the next bundle start from the real number instead of from a blank.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim table agreement" "builds the shim's shared object and reads its exported names with nm"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "shim table agreement: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

census=crates/shim/census/luanti.symbols.txt
grep -v '^#' "$census" | grep . | sort -u > "$work/census.txt"
echo "shim table agreement: the census is $(wc -l < "$work/census.txt") names from $census"

so=$work/libanyandroid_shim_luanti.so
SHIM_GUEST=luanti bash scripts/build-shim.sh "$so" | sed 's/^/  /'
nm -D --defined-only "$so" | awk '{print $3}' | sed 's/@.*//' | sort -u > "$work/so.txt"
echo "shim table agreement: the shared object exports $(wc -l < "$work/so.txt") names in total"

cargo run -q -p anyandroid-native --example shim_table -- 2>/dev/null | sed 's/@.*//' | sort -u > "$work/table.txt"
echo "shim table agreement: the table answers $(wc -l < "$work/table.txt") names in total"

comm -12 "$work/census.txt" "$work/so.txt" > "$work/in-so.txt"
comm -12 "$work/census.txt" "$work/table.txt" > "$work/in-table.txt"
comm -13 "$work/in-table.txt" "$work/in-so.txt" > "$work/only-so.txt"
comm -23 "$work/in-table.txt" "$work/in-so.txt" > "$work/only-table.txt"
comm -23 "$work/census.txt" "$work/in-so.txt" > "$work/neither-so.txt"

echo "shim table agreement: of the census, the shared object answers $(wc -l < "$work/in-so.txt") names and the table answers $(wc -l < "$work/in-table.txt")"
echo "shim table agreement: $(wc -l < "$work/only-so.txt") names the shared object answers and the table does not, $(wc -l < "$work/only-table.txt") the other way round, and $(wc -l < "$work/neither-so.txt") the shared object does not answer at all"

# The table's own names that the shared object does not export: a real invariant, with today's two declared in the tree.
if ! diff -u crates/native/shim-table-only.txt "$work/only-table.txt" > "$work/only-table.diff"; then
  cat "$work/only-table.diff" | sed 's/^/  /'
  fail "the names the table answers and the shared object does not are not the ones crates/native/shim-table-only.txt records"
else
  echo "shim table agreement: the $(wc -l < "$work/only-table.txt") names only the table answers are the ones the tree records"
fi

# The gap, exactly: a name leaving it or joining it has to be recorded in the same bundle.
if ! diff -u crates/native/shim-table-gap.txt "$work/only-so.txt" > "$work/gap.diff"; then
  cat "$work/gap.diff" | sed 's/^/  /'
  fail "the gap between the shared object and the table is not the one crates/native/shim-table-gap.txt records, so the number in the record is not the number in the tree"
else
  echo "shim table agreement: the gap is the $(wc -l < "$work/only-so.txt") names crates/native/shim-table-gap.txt records, and the row fails when it changes"
fi

# A gap of zero would mean the two agree on every census name, and then the file recording the gap has to be empty in the
# same bundle: the row would fail on the diff above until it was. Printed here so the day the gap closes is visible.
if [ "$(wc -l < "$work/only-so.txt")" -eq 0 ]; then
  echo "shim table agreement: the gap is empty, so every census name the shared object answers is one the table answers too"
fi

if [ "$failures" -ne 0 ]; then
  echo "shim table agreement: verdict - $failures check(s) failed"
  exit 1
fi
echo "shim table agreement: of the $(wc -l < "$work/census.txt") census names the shared object answers $(wc -l < "$work/in-so.txt") and the table $(wc -l < "$work/in-table.txt"); $(wc -l < "$work/only-so.txt") are answered by the shared object alone and $(wc -l < "$work/only-table.txt") by the table alone, and both lists are the ones the tree records"
