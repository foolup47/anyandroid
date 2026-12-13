#!/bin/bash
# The JNI environment table against the pinned header: the length, the index of every entry this environment
# answers, and the loader's runner reading the same length instead of writing its own (docs/DECISIONS.md
# entry 364). The defect this row exists for: the environment's table was 232 entries while the header's
# `struct JNINativeInterface` has 233, so a guest calling entry 232 - GetObjectRefType - indexed one word
# past the end of the table.
set -u
python3 scripts/jni-table.py || { echo "shim jni table: the constants disagree with the header"; exit 1; }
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
cargo build -q -p anyandroid-loader --example elfrun 2>&1 | tail -3
echo "shim jni table: 233 entries, entry 232 inside the table, and the runner reads the same length"
