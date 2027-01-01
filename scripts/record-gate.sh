#!/usr/bin/env bash
# The record gate: the rows whose subject is `docs/DECISIONS.md`, run together, after the entry is final, against their own
# log (docs/DECISIONS.md entry 806).
#
# Why it is a second gate rather than a chunk order. The executable tree is hashed with the record left out - the record
# carries the entry that states the hash, so it cannot be part of what that hash certifies - and the entry is written last.
# A pass therefore cannot certify the entry it is part of: every cut before this one shipped a log whose record rows had read
# a record that did not yet contain the entry the log was evidence for, and three of them read a different number of
# headings from the bundle's (801: 393 read against 391; 803: 394 against 393; 804: 397 against 394).
#
# So the two gates certify two things. `scripts/gate.sh` certifies the executable tree and never asks the record for a
# verdict. This one certifies the record, runs unchunked, and writes `target/record-gate.log` with a marker naming both the
# tree and how many headings it read, then one summary line. The entry quotes both.
#
# Usage: bash scripts/record-gate.sh [--list]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# One base for every record row that compares the record with an earlier state, computed here rather than by each row. A row
# that picks its own fallback picks a wrong one in silence: `HEAD~1` cannot see an edit made across two commits, and
# `origin/main` is HEAD in CI, so the row compares the record with itself and reports it unchanged. The order is the push's
# own base first, then where the cut branched from the remote, then the previous commit, and each is named in the rows' own
# output so a reader sees which was used (docs/DECISIONS.md entry 837).
# An explicit ENTRY_BASE wins, because a caller who names a base has a reason to: the first version recomputed it
# unconditionally, so `ENTRY_BASE=9a80c7b9 bash scripts/record-gate.sh` still measured the merge base and the log said so
# while the entry claimed the named one (docs/DECISIONS.md entry 839).
if [ -n "${ENTRY_BASE:-}" ]; then
  ENTRY_BASE_SOURCE="named by the caller"
elif [ -n "${GITHUB_EVENT_BEFORE:-}" ] && [ "$(printf '%s' "$GITHUB_EVENT_BEFORE" | tr -d '0')" != "" ]; then
  ENTRY_BASE=$GITHUB_EVENT_BEFORE
  ENTRY_BASE_SOURCE="the push's own event base"
elif [ "$(git rev-parse HEAD)" != "$(git merge-base HEAD origin/main 2>/dev/null || git rev-parse HEAD~1)" ]; then
  ENTRY_BASE=$(git merge-base HEAD origin/main 2>/dev/null || git rev-parse HEAD~1)
  ENTRY_BASE_SOURCE="the merge base with the remote's main"
else
  ENTRY_BASE=$(git rev-parse HEAD~1)
  ENTRY_BASE_SOURCE="the previous commit, because there is no remote to measure from"
fi
export ENTRY_BASE
# Printed for a run, and not for `--list` or `--marker`: those two answer what the rows are, and a line of prose in that
# output is read by `scripts/row-record-gate-split.py` as a row named `record` (docs/DECISIONS.md entry 839).
case "${1:-}" in
  --list|--marker) ;;
  *)
    # Into the log as well as to stdout: the entry cites the log, and a line a reader cannot find in the artifact is a claim
    # rather than evidence. The rows print their own label for the base, and only this line can say which of the three
    # sources it came from (docs/DECISIONS.md entry 839).
    base_line="record gate: the base for the rows that compare the record is $ENTRY_BASE ($ENTRY_BASE_SOURCE, $(git rev-list --count "$ENTRY_BASE..HEAD") commit(s) before HEAD)"
    echo "$base_line"
    ;;
esac

ROWS=(
  "python3 scripts/row-entry-newest-block.py"
  "bash scripts/row-entry-tree-once.sh"
  "python3 scripts/entry-cold-gate.py"
  "bash scripts/row-entry-citations.sh"
  "python3 scripts/row-entry-history.py"
  "bash scripts/row-entry-quote-identities.sh"
  "bash scripts/row-entry-numbers.sh"
  "python3 scripts/row-entry-numstat.py"
  "python3 scripts/row-entry-diff-total.py"
  "bash scripts/row-entry-diff-base.sh"
  "bash scripts/row-entry-claims.sh"
  "bash scripts/row-entry-figures.sh"
  # The newest entry's prose numbers against the figures block that row certifies: a sentence that states a number the block
  # does not carry is the one class of stale figure the block itself cannot see (docs/DECISIONS.md entry 925).
  "python3 scripts/row-entry-prose-numbers.py"
  "bash scripts/row-entry-structure.sh"
  "bash scripts/row-entry-names-code.sh"
  "bash scripts/row-entry-quoted-expressions.sh"
  "bash scripts/row-entry-tree-corrections.sh"
  "python3 scripts/row-entry-fence-list-parity.py"
  "bash scripts/row-entry-block-supersessions.sh"
  "python3 scripts/entry-tree-hash.py"
  "bash scripts/row-entry-blocks-guard.sh"
  # After the guard row, not before it: entry 704 quotes the line that row prints, and a fence check that runs earlier
  # cannot see it (docs/DECISIONS.md entry 807).
  "python3 scripts/entry-fence-coverage.py --strict"
  "bash scripts/row-record-honesty.sh"
)

if [ "${1:-}" = "--list" ]; then
  printf '%s\n' "${ROWS[@]}"
  exit 0
fi

# The pass sentence is written and read in one place, shared with the gate that writes it: a reader that knows
# only the form written when every row measured refuses the form the gate now writes whenever a row printed NOT RUN
# (docs/DECISIONS.md entry 895).
. "$(dirname "$0")/gate-sentence.sh"
LOG=${RECORD_GATE_LOG:-target/record-gate.log}
tree=$(python3 scripts/entry-tree-recipe.py HEAD 2>/dev/null | cut -d' ' -f1)
headings=$(grep -c '^## [0-9]*\. ' docs/DECISIONS.md || true)
record=$(sha256sum docs/DECISIONS.md | cut -c1-8)
commit=$(git rev-parse HEAD)
# The record the gate reads has to be the record the tip holds. Three cuts shipped a log whose record rows had read more
# headings than the commit they certified - 393 against 391, 394 against 393, 397 against 394 - which means they read a working
# file that was never committed in that shape, and the digest in their markers named a file no commit holds
# (docs/DECISIONS.md entry 807). The committed copy is hashed here and a difference is a failure, not a note.
committed=$(git show HEAD:docs/DECISIONS.md 2>/dev/null | sha256sum | cut -c1-8)
MARKER="record gate: tree ${tree:-unknown} commit ${commit:-unknown} record ${record:-unknown} headings ${headings:-0}"
if [ "${1:-}" = "--marker" ]; then
  printf '%s\n' "$MARKER"
  exit 0
fi
if [ "$record" != "$committed" ]; then
  echo "record gate: FAILED: docs/DECISIONS.md is $record in the worktree and $committed at HEAD $commit, so this gate would certify a record no commit holds" >&2
  exit 1
fi
# The figures row's evidence is the code pass, so a completed one has to be here and named. A log with no merge line is a pass
# that did not finish, and `entry-figures.py` already refuses a log from a different tree.
# The log a cut's figures were certified against is kept under the tree it was cut at, so a later cut's gate cannot overwrite
# the evidence an earlier entry cites: a log at the default path is the latest cut's, not necessarily this one's
# (docs/DECISIONS.md entry 878).
code_log=${GATE_LOG:-}
if [ -z "$code_log" ]; then
  if [ -n "${tree:-}" ] && [ -f "target/gate-${tree}.log" ]; then
    code_log="target/gate-${tree}.log"
  else
    code_log=target/gate.log
  fi
fi
if [ ! -f "$code_log" ]; then
  echo "record gate: FAILED: there is no code log at $code_log, so the figures row has no evidence to compare the entry with" >&2
  exit 1
fi
# A CI job log prefixes every line with an ISO timestamp, and the gate's own lines are what this gate reads. Stripping the
# prefix here rather than asking the operator to is the difference between a record gate that can read CI's log and one that
# never can (docs/DECISIONS.md entry 895).
if grep -qm1 -E '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z ' "$code_log"; then
  code_log_stripped=$(mktemp)
  gate_log_strip_ci_prefix "$code_log" "$code_log_stripped"
  code_log=$code_log_stripped
  trap 'rm -f "$code_log_stripped"' EXIT
fi
if ! gate_sentence_is_pass "$code_log"; then
  echo "record gate: FAILED: $code_log carries no pass line in either form ('all rows passed' or 'no row failed'), so it is a pass that did not finish and the figures row would compare the entry with a fragment" >&2
  exit 1
fi
# A log is evidence for the tree it was cut at and for no other. Without this check the resolution above would still let a run
# be certified by another tree's pass whenever no log matches this tree - which is the defect, arriving quietly rather than
# loudly. A run whose figures were certified at another tree is refused here, before any row reads them
# (docs/DECISIONS.md entry 878).
log_tree=$(grep -m1 '^pass: run ' "$code_log" | awk '{for(i=1;i<=NF;i++) if($i=="tree") print $(i+1)}' || true)
if [ -n "${tree:-}" ] && [ "${log_tree:-unknown}" != "$tree" ]; then
  echo "record gate: FAILED: $code_log's markers name tree ${log_tree:-unknown} and this commit's executable tree is $tree, so these figures were certified at another tree and this run is not certified by its own cut" >&2
  exit 1
fi
mkdir -p "$(dirname "$LOG")"
: > "$LOG"
: > "$LOG" 2>/dev/null || true
printf '%s\n' "$MARKER" | tee -a "$LOG"
# The base and the source it came from, in the log the entry cites rather than only on stdout: a reader with the artifact
# has to be able to tell a named base from a computed one, and only this line says which (docs/DECISIONS.md entry 839).
printf '%s\n' "$base_line" >> "$LOG"
printf 'record gate: the code log it reads is %s, whose markers name %s\n' "$code_log" "$(grep -m1 '^pass: run ' "$code_log" | awk '{for(i=1;i<=NF;i++) if($i=="tree") print $(i+1)}')" | tee -a "$LOG"

failures=0
for row in "${ROWS[@]}"; do
  printf '==== %s\n' "$row" >> "$LOG"
  if GATE_LOG="$code_log" bash -c "$row" >> "$LOG" 2>&1; then
    printf 'row passed\n' >> "$LOG"
  else
    printf 'row FAILED (exit %s)\n' "$?" >> "$LOG"
    failures=$((failures + 1))
  fi
done
# The entries whose blocks quote gate output are read against both logs together: before the split every one of those lines
# was in one file, and after it the code rows write one and the record rows the other (docs/DECISIONS.md entry 807). The
# combined file is built here, after the rows above have run, and the row reads it rather than either log alone.
cat "$code_log" "$LOG" > target/record-gate-combined.log
printf '==== entry blocks over both logs\n' >> "$LOG"
if python3 scripts/entry-blocks.py docs/DECISIONS.md target/record-gate-combined.log --kind log --entry 93 --entry 721 --entry 742 --entry 725 --entry 726 --entry 727 --entry 902 --entry 728 --entry 731 --entry 732 --entry 735 --entry 740 --entry 95 --entry 96 --entry 97 --entry 98 --entry 99 --entry 100 --entry 101 --entry 102 --entry 103 --entry 105 --entry 916 --entry 922 --entry 923 >> "$LOG" 2>&1; then
  printf 'row passed\n' >> "$LOG"
else
  printf 'row FAILED (exit %s)\n' "$?" >> "$LOG"
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  printf 'record gate: %d of %d row(s) failed, in %s\n' "$failures" "${#ROWS[@]}" "$LOG" | tee -a "$LOG"
  exit 1
fi
printf 'record gate: all %d row(s) passed over %s heading(s) at tree %s, in %s\n' "$((${#ROWS[@]} + 1))" "${headings:-0}" "${tree:-unknown}" "$LOG" | tee -a "$LOG"
