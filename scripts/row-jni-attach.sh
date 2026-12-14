#!/bin/bash
# Attaching a thread: a second thread gets its own environment, the main thread's is unchanged after it, and the
# thread pointer is left where it was - the guest's %fs image is not ours to move (docs/DECISIONS.md entry 372).
# Measured through the JavaVM table's own entries in crates/native/tests/jni_attach.rs.
set -u
out=$(cargo test -p anyandroid-native --test jni_attach 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni attach: a thread's environment is not what the design requires"
  exit 1
}
echo "shim jni attach: a second thread gets its own environment, the main thread's is unchanged after it attaches and detaches, and the thread pointer does not move"
