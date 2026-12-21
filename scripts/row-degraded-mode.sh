#!/bin/bash
# Does every row with an optional dependency still pass when that dependency is absent?
#
# Why this exists: three rows in one cut were green on the host that carried what they read and red on the host that did
# not. The reconciliation row reached five arms only through the object, the entry-figures row failed instead of reporting
# an uncompared figure, and the drift parser crashed on a summary line its census producer prints. Each was found on CI
# after a push, which is the expensive place to find it (docs/DECISIONS.md entry 678).
#
# What it does: moves every optional dependency the tree knows about out of the way, then runs each row that reads one and
# asserts two things - it exits 0, and it prints a line saying what it did not measure. A row that fails there is a row
# that will fail on the machine every commit runs on, and a row that passes silently is worse: it certifies a figure it
# never measured.
#
# What it cannot cover: rows that need a toolchain to run at all. cargo, clang and the oracle wheel are required rather
# than optional - a row without them cannot produce a weaker answer, only no answer - so they are listed in the script's
# own inventory below and are not hidden here. The inventory is the list of what this row covers and what it does not.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:${PATH:-}"

# The optional dependencies, and the rows that read each one:
#   /tmp/libluanti-arm64.so   row-arm64-object-coverage.sh, row-arm64-arm-row-reconciliation.sh, entry-figures.py
#   the census at $LUANTI_CENSUS   row-arm64-object-drift.sh (the translator's per-word census over that object)
#
# The census has no default path here. It used to default to /tmp/tc677.txt, which is 677's file: on a host that still had
# it, this row hid an earlier tree's census and then certified the rows that read it, and the path stayed alive in the tree
# after entry-figures stopped using it (docs/DECISIONS.md entry 680). Unset means the drift row is already in the mode CI
# runs, and this row says so rather than hiding a file it invented.
# The object the rows fetch, in the cache scripts/arm64-object.sh fills: hidden here so the rows that read it run in the
# configuration a host with no network has, which is the configuration CI had until 686 (docs/DECISIONS.md entry 686).
object=${LUANTI_OBJECT:-${A5_CACHE:-$HOME/.cache/a5}/libluanti-arm64-468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1.so}
census=${LUANTI_CENSUS:-}
hidden=()
restore() {
  local p
  for p in ${hidden[@]+"${hidden[@]}"}; do
    if [ -e "$p.degraded-mode" ]; then mv "$p.degraded-mode" "$p"; fi
  done
}
trap restore EXIT INT TERM HUP
hide() {
  local p=$1
  if [ -e "$p" ]; then
    mv "$p" "$p.degraded-mode"
    hidden+=("$p")
    echo "degraded mode: $p moved aside for this run"
  else
    echo "degraded mode: $p was already absent, so this host is already in the mode CI runs"
  fi
}
hide "$object"
# And the source the fetch reads: a row that fetches its input does not skip because one cached copy is missing, it fetches
# again - so the configuration a host with no network has is an empty cache, not a hidden file. This is the mode CI was in
# until 686, and a row that passes in it is a row that measured nothing (docs/DECISIONS.md entry 686).
empty_cache=$(mktemp -d)
export A5_CACHE=$empty_cache
echo "degraded mode: A5_CACHE is an empty directory, so a row that fetches its object cannot"
if [ -n "$census" ]; then
  hide "$census"
else
  echo "degraded mode: no census is configured, so the drift row is already in the mode CI runs"
fi

failures=0
check() {
  local what=$1
  shift
  local out
  if ! out=$("$@" 2>&1); then
    echo "degraded mode: FAILED: $what exited non-zero with its optional dependency absent:"
    printf '%s\n' "$out" | tail -6
    failures=$((failures + 1))
    return
  fi
  # The line a row prints when it did not measure something is not one phrasing: the two coverage rows say "skipped:",
  # the arm row says the probe "is the committed corpora alone", and entry-figures says which keys are "not compared". The
  # pattern names all three rather than the one a single row happened to use (docs/DECISIONS.md entry 678). The text is read
  # through a here-string and a single sed, not a pipe into `grep -q`: a reader that exits early leaves the writer to die of
  # SIGPIPE, which is the defect scripts/row-pipe-closure.sh exists for and it caught this row on its first gate run.
  local mode_line
  mode_line=$(sed -n '/skipped[,:]\|not compared\|NOT RUN\|is not on this host\|probe is the committed corpora/{p;q;}' <<< "$out")
  if [ -n "$mode_line" ]; then
    echo "degraded mode: $what exits 0 and names what it did not measure: $mode_line"
  else
    echo "degraded mode: FAILED: $what exits 0 and prints no skip or not-compared line, so a reader cannot tell what it did not measure"
    failures=$((failures + 1))
  fi
}

# The three rows whose *behaviour* depends on the absent files, and only those. `entry-figures.py` was in this list and is
# out: its numbers cannot change when the object and the census are absent - it reports those keys as uncompared - and the
# path that reports them is exercised by every CI run, because no CI host carries either file. What running it here added
# was a second full measurement pass (the pair, the b5c fixture, the crate tests and the coverage rows again) inside a row
# that is itself inside the gate, which is how 678's Windows job came to spend twenty-one minutes in one gate step
# (docs/DECISIONS.md entry 679). A row that re-runs the gate's own work to prove a skip line is a cost with no assertion
# behind it.
# These three rows fetch the object they measure now (scripts/arm64-object.sh, the same pinned APK the a5 rows use), so
# hiding a cached file no longer makes them skip - they fetch another. The state they can be put in is a named object that
# is not there, which is what a caller measuring a different object gets when the path is wrong, and that is what this
# exercises: the override's own failure, printed as the row's skip reason (docs/DECISIONS.md entry 686).
export LUANTI_OBJECT=${TMPDIR:-/tmp}/no-such-object-for-degraded-mode.so
check "object coverage" bash scripts/row-arm64-object-coverage.sh
# The arm row is not checked here: with no object it runs on the committed corpora alone, which is its normal state on a
# host without one rather than a degraded one, and its own line says so (docs/DECISIONS.md entry 686).
check "object drift" bash scripts/row-arm64-object-drift.sh
unset LUANTI_OBJECT

if [ "$failures" -ne 0 ]; then
  echo "degraded mode: $failures row(s) do not degrade - they fail or pass silently where CI runs them"
  exit 1
fi
echo "degraded mode: 2 row(s) run with the object they read named and absent, each exits 0 and prints the line that says what it did not measure"
