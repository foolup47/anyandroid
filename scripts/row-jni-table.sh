#!/bin/bash
# The JNI environment table against the pinned header: the length, the index of every entry this environment
# answers, and the loader's runner reading the same length instead of writing its own (docs/DECISIONS.md
# entry 364). The defect this row exists for: the environment's table was 232 entries while the header's
# `struct JNINativeInterface` has 233, so a guest calling entry 232 - GetObjectRefType - indexed one word
# past the end of the table.
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
python3 scripts/jni-table.py || { echo "shim jni table: the constants disagree with the header"; exit 1; }
# Every sentence that names how many entries this environment answers has to name the number it answers
# (docs/DECISIONS.md entry 370): a comment that says six while the test asserts nine reads green and misinforms.
python3 scripts/jni-answered-count.py || { echo "shim jni table: a sentence naming the answered count disagrees with the table"; exit 1; }
out=$(cargo test -p anyandroid-native the_last_entry_of_the_header_is_inside_the_table 2>&1)
# The lib test has to be the one that ran: this crate builds three test binaries and a filter that matched
# nothing still prints "test result: ok. 0 passed", which reads like a pass (the print-nobody-asserts defect).
grep -q 'jnienv::tests::the_last_entry_of_the_header_is_inside_the_table \.\.\. ok' <<<"$out" || {
  printf '%s\n' "$out" | tail -20
  echo "shim jni table: entry 232 is not inside the table"
  exit 1
}
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -20
  echo "shim jni table: the lib test did not report one passed"
  exit 1
}
# The refusal table is generated from the header, so the checked-in copy has to be what the header produces now.
tmp=$(mktemp)
python3 scripts/jni-table.py --emit "$tmp" >/dev/null || { echo "shim jni table: the refusal table could not be generated"; exit 1; }
# rustfmt writes the checked-in file, so the comparison has to be against a formatted copy of what the header emits.
rustfmt --edition 2021 "$tmp" || { echo "shim jni table: the generated refusal table does not parse"; exit 1; }
if ! diff -q "$tmp" crates/native/src/jni_refusals.rs >/dev/null; then
  diff "$tmp" crates/native/src/jni_refusals.rs | head -10
  rm -f "$tmp"
  echo "shim jni table: the checked-in refusal table is not what the header produces"
  exit 1
fi
rm -f "$tmp"
# A native that calls an entry this environment does not answer has to be told which entry it called: the child
# process is the native, calls index 228 through the environment's own table, and the parent reads its stderr.
out=$(cargo test -p anyandroid-native --test jni_refusal 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -20
  echo "shim jni table: a refused entry did not name itself to the native that called it"
  exit 1
}
cargo build -q -p anyandroid-loader --example elfrun 2>&1 | tail -3
echo "shim jni table: 233 entries, entry 232 inside the table, the refusals generated from the header, a refused entry names itself, and the runner reads the same length"
