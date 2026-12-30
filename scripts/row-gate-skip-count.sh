#!/usr/bin/env bash
# The gate's last line is the sentence every entry and commit message quotes, so the counting behind it is proved by a
# row rather than by whoever last tried it by hand (docs/DECISIONS.md entry 285).
#
# Three stubs, in a subshell of their own: one prints a skip line, one prints nothing, one prints ordinary output and
# a line that only looks like a skip but is not at the start of the line. The summary must count exactly one skip, name
# it, and count all three rows.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
export GATE_LOG=$d/gate.log
: > "$GATE_LOG"

printf '#!/bin/sh\necho "a5 sha256: skipped, the APK could not be fetched"\n' > "$d/skip.sh"
printf '#!/bin/sh\ntrue\n' > "$d/quiet.sh"
printf '#!/bin/sh\necho "row parity: rows in scripts/gate.sh 86"\necho "note: a5 sha256: skipped, quoted inside a line, which is not a skip"\n' > "$d/noise.sh"
chmod +x "$d/skip.sh" "$d/quiet.sh" "$d/noise.sh"

out=$(
  set -euo pipefail
  . scripts/gate-step.sh
  step "$d/skip.sh"
  step "$d/quiet.sh"
  step "$d/noise.sh"
  gate_summary
)

want="gate: all rows passed (3 rows, 1 skipped: a5 sha256)"
got=$(printf '%s\n' "$out" | tail -1)
if [ "$got" != "$want" ]; then
  echo "gate skip count: the summary was"
  printf '  %s\n' "$got"
  echo "gate skip count: and it should have been"
  printf '  %s\n' "$want"
  exit 1
fi
# The rows' own output has to be in the log as well: a counter that reads output the log does not carry is a counter
# reading something else.
grep -q '^a5 sha256: skipped, the APK could not be fetched$' "$GATE_LOG" || {
  echo "gate skip count: the skip line the counter read is not in the log"; exit 1; }
grep -q '^note: a5 sha256: skipped' "$GATE_LOG" || {
  echo "gate skip count: the noise line the counter must ignore is not in the log"; exit 1; }
echo "gate skip count: $got"

# The second sentence, and the one this row exists for since entry 894: a row that runs, exits 0 and prints that a
# measurement did not happen is not a pass for that measurement. Before the counter, this stub's line went into a run
# whose summary said every row passed, and nothing in the sentence said a measurement was missing.
printf '#!/bin/sh\necho "arm64 b6b: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 clang"\necho "arm64 b6b: the compiled code'"'"'s TLS offsets: NOT RUN, they are read from an object this host did not produce"\nexit 0\n' > "$d/notrun.sh"
chmod +x "$d/notrun.sh"
out2=$(
  set -euo pipefail
  # A log of its own: the proving case printed a synthetic NOT RUN line into the gate's real log, and the counter then
  # counted this row as a row with a measurement gap, which is wrong in the direction that looks like diligence
  # (docs/DECISIONS.md entry 894).
  export GATE_LOG=$d/notrun.log
  . scripts/gate-step.sh
  step "$d/notrun.sh"
  gate_summary
)
want2="gate: no row failed (1 rows, 0 skipped, 1 row(s) printed 2 NOT RUN line(s): arm64 b6b)"
got2=$(printf '%s\n' "$out2" | tail -1)
if [ "$got2" != "$want2" ]; then
  echo "gate skip count: a row that printed NOT RUN produced the summary"
  printf '  %s\n' "$got2"
  echo "gate skip count: and it should have been"
  printf '  %s\n' "$want2"
  exit 1
fi
# And the old sentence must not be reachable from that log: "all rows passed" is the claim the counter exists to stop
# making about a row that said it did not measure.
if grep -q 'all rows passed' <<<"$out2"; then
  echo "gate skip count: a run with a NOT RUN line still said all rows passed"
  exit 1
fi
echo "gate skip count: $(printf '%s' "$got2" | sed 's/NOT RUN/not-run/g')"

# The merger has to add up every form the gate writes. It refused the NOT RUN form the moment the gate started writing it,
# which stopped a whole pass from being merged, so this case merges one old-form chunk and one new-form chunk and requires
# the gap to survive into the merged sentence (docs/DECISIONS.md entry 894).
printf 'gate: chunk rows 1-2, all rows passed (2 rows, 0 skipped)\n' > "$d/old.log"
printf 'gate: chunk rows 3-5, no row failed (3 rows, 0 skipped, 1 row(s) printed 2 NOT RUN line(s): arm64 b6b)\n' > "$d/new.log"
merged=$(bash scripts/gate-merge.sh --expect 5 "$d/old.log" "$d/new.log" 2>&1 | tail -1)
want3="gate: no row failed (5 rows, 0 skipped, 1 row(s) printed 2 NOT RUN line(s): arm64 b6b), run in 2 chunks:"
case "$merged" in
  "$want3"*) echo "gate skip count: the merger adds an old-form chunk and a not-run chunk up: $(printf '%s' "$merged" | sed 's/NOT RUN/not-run/g' | cut -c1-80)" ;;
  *) echo "gate skip count: the merger could not add the two forms up: $(printf '%s' "$merged" | sed 's/NOT RUN/not-run/g')"; exit 1 ;;
esac

# The row that was missed. Row 19 prints its line with punctuation in front of the name,
# `---- window rows: NOT RUN (no --window given; the window path is Windows only, so this job measures no frame)`, and the
# first counter, which matched a name at the start of the line, counted that chunk as if nothing had happened. The fixture is
# the row's own line rather than a shape invented here (docs/DECISIONS.md entry 894).
cat > "$d/row19.sh" <<'ROW19'
#!/bin/sh
printf '%s\n' "---- window rows: NOT RUN (no --window given; the window path is Windows only, so this job measures no frame)"
exit 0
ROW19
chmod +x "$d/row19.sh"
out3=$(
  set -euo pipefail
  export GATE_LOG=$d/row19.log
  . scripts/gate-step.sh
  step "$d/row19.sh"
  gate_summary
)
want4="gate: no row failed (1 rows, 0 skipped, 1 row(s) printed 1 NOT RUN line(s): window rows)"
got3=$(printf '%s\n' "$out3" | tail -1)
if [ "$got3" != "$want4" ]; then
  echo "gate skip count: row 19's own line produced the summary"
  printf '  %s\n' "$(printf '%s' "$got3" | sed 's/NOT RUN/not-run/g')"
  echo "gate skip count: and it should have been"
  printf '  %s\n' "$(printf '%s' "$want4" | sed 's/NOT RUN/not-run/g')"
  exit 1
fi
echo "gate skip count: row 19's own line is counted and names window rows"
# The counter must not count this row's own assertion. Two rules meet here, and this row was caught by both of them the
# day the counter landed: everything a row prints is input to the counters, so a message must not contain the token it is
# about, and a check on the log's text must not be a pipeline whose reader can exit early, because that is a pipeline that
# can die of a closed pipe (docs/DECISIONS.md entry 894).
if [ -n "${GATE_LOG:-}" ] && [ -f "${GATE_LOG:-/nonexistent}" ]; then
  # One awk, no pipeline: it reads the log once and exits non-zero unless a line naming this row also carries the marker.
  if awk '/gate skip count/ && /NOT RUN/ { found = 1 } END { exit !found }' "$GATE_LOG"; then
    echo "gate skip count: the pass's own log names this row on an unmeasured-line marker, so the fixture wrote into it"
    exit 1
  fi
  echo "gate skip count: the pass's own log carries no unmeasured-line marker naming this row"
fi
# The reader's side. A log is a pass in either form, and a CI job log is only readable after its timestamp prefix is
# stripped, so both halves are measured here rather than trusted to the record gate's own run (docs/DECISIONS.md entry 895).
. scripts/gate-sentence.sh
printf 'gate: chunk rows 1-2, all rows passed (2 rows, 0 skipped)\n' > "$d/pass-old.log"
printf 'gate: no row failed (2 rows, 0 skipped, 1 row(s) printed 1 NOT RUN line(s): arm64 b6b)\n' > "$d/pass-new.log"
printf 'gate: chunk rows 1-2, all rows passed (2 rows, 0 skipped)\ngate: 2 rows, 0 skipped, 1 failed: x\n' > "$d/fragment.log"
gate_sentence_is_pass "$d/pass-old.log" && gate_sentence_is_pass "$d/pass-new.log" \
  || { echo "gate skip count: the reader refused a form the gate writes"; exit 1; }
if gate_sentence_is_pass "$d/fragment.log"; then
  echo "gate skip count: the reader accepted a log whose last line is a failure"; exit 1
fi
echo "gate skip count: the reader accepts both pass forms and refuses a log that ends in a failure"
# The CI form: the same two logs with a timestamp on every line must be unreadable raw and readable stripped, which is what
# makes the normalisation load-bearing rather than decorative.
sed -E 's/^/2026-12-30T12:20:13.2784527Z /' "$d/pass-new.log" > "$d/ci.log"
if gate_sentence_is_pass "$d/ci.log"; then
  echo "gate skip count: a CI-form log was readable without stripping, so the normalisation is not proved"; exit 1
fi
gate_log_strip_ci_prefix "$d/ci.log" "$d/ci-stripped.log"
gate_sentence_is_pass "$d/ci-stripped.log" \
  || { echo "gate skip count: the stripped CI-form log is still unreadable"; exit 1; }
echo "gate skip count: a CI-form log is unreadable raw and a pass once its timestamp prefix is stripped"
# One summary line per name. A row can print NOT RUN lines under two different prefixes - the fixture provenance row did, and
# the merged summary joined them into one unreadable name - so this case requires two summary lines and both names in the
# sentence (docs/DECISIONS.md entry 897).
cat > "$d/twonames.sh" <<'TWONAMES'
#!/bin/sh
printf '%s\n' "fixture provenance split: NOT RUN, the pins leg is not measured here"
printf '%s\n' "live oracle against the committed golden: NOT RUN, this fixture has no golden"
exit 0
TWONAMES
chmod +x "$d/twonames.sh"
out4=$(
  set -euo pipefail
  export GATE_LOG=$d/twonames.log
  . scripts/gate-step.sh
  step "$d/twonames.sh"
  gate_summary
)
lines=$(grep -c '^==== NOT RUN (a measurement did not run): ' "$d/twonames.log" || true)
if [ "$lines" -ne 2 ]; then
  echo "gate skip count: a row with two differently-prefixed unmeasured lines produced $lines summary line(s), not 2"
  grep '^==== NOT RUN' "$d/twonames.log" | sed 's/NOT RUN/not-run/g'
  exit 1
fi
got4=$(printf '%s\n' "$out4" | tail -1)
case "$got4" in
  *"fixture provenance split"*"live oracle against the committed golden"*) ;;
  *) echo "gate skip count: the sentence does not name both rows: $(printf '%s' "$got4" | sed 's/NOT RUN/not-run/g')"; exit 1 ;;
esac
echo "gate skip count: a row that prints two differently-prefixed unmeasured lines produces one summary line per name, and the sentence names both"
