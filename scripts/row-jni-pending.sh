#!/bin/bash
# The pending-exception rules, both halves: the safe set is the specification's list checked against the pinned
# header (scripts/jni-pending-safe.py), and the three shapes a native sees are measured from the native's side in
# crates/native/tests/jni_pending.rs (docs/DECISIONS.md entry 369).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
python3 scripts/jni-pending-safe.py || { echo "shim jni pending: the safe set is not the specification's list"; exit 1; }
out=$(cargo test -p anyandroid-native --test jni_pending 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni pending: the native's view of a pending exception is not what the specification requires"
  exit 1
}
echo "shim jni pending: check-delete-return completes, an entry outside the safe set stops the native by name, and the pending slot survives a frame pop"
