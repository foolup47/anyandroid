#!/usr/bin/env bash
# Order the translation worklist by the pinned object rather than by the refusal count (docs/DECISIONS.md entry 921).
#
# Why this row: the worklist was ordered by how many cases a family refused, and two cuts went to the SIMD saturating
# family, which is worth six words in the pinned object. A count of hand-written cases is a guess about what code does;
# the object is what the code does. This row prints the ordering from the object, the COVERED table and the refused list,
# so the order can be checked rather than believed, and so it moves when any of the three moves.
#
# It skips when the object is not on this host, like the drift row, and it refuses when the ordering it prints is empty
# while a refused list was supplied - an empty ordering means the instrument is broken, not that nothing is left to do.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# cargo is not on the PATH of every host this runs on, and a row that silently loses its build is a row that compares a
# list it never produced: the toolchain's own directory is prepended rather than assumed (docs/DECISIONS.md entry 921).
export PATH="$HOME/.cargo/bin:$PATH"
fetch_rc=0
object=$(bash scripts/arm64-object.sh) || fetch_rc=$?
if [ "$fetch_rc" -eq 3 ]; then
  echo "object worklist: skipped, the pinned object's bytes never came (scripts/arm64-object.sh exit 3), which is an environment"
  exit 0
fi
if [ "$fetch_rc" -ne 0 ]; then
  echo "object worklist: FAILED: scripts/arm64-object.sh exit $fetch_rc: bytes came back that are not the pinned object"
  exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The refused list is the pair row's own output, one line per refusal: the fixture, the offset and the word. Taken from a
# build of the pair example rather than from a file, so the list cannot go stale against the table.
cargo build -q -p anyandroid-arm64 --example pair
: > "$work/refused.txt"
for d in fixtures/arm64/*/prebuilt; do
  [ -f "$d/cases.text" ] || continue
  rung=$(basename "$(dirname "$d")")
  # `|| true`: the pair example exits non-zero when a fixture differs, and a refusal is not a failure of this row.
  ./target/debug/examples/pair "$d/cases.text" 0x0 "$d/cases.syms" 2>&1 \
    | sed -nE 's/.*refused a form at (0x[0-9a-f]+) on (0x[0-9a-f]+).*/'"$rung"' \1 \2/p' >> "$work/refused.txt" || true
done
python3 scripts/arm64-object-worklist.py "$object" "$work/refused.txt"
# The instrument has to be able to order something, so a run whose refused list is empty reds here rather than printing a
# table with no rows and reading as a pass.
if [ ! -s "$work/refused.txt" ]; then
  echo "object worklist: FAILED: no refused word was collected, so the ordering measured nothing"
  exit 1
fi
echo "object worklist: $(wc -l < "$work/refused.txt") refused word(s) collected from the corpora and ordered by the object's own words"
