#!/bin/bash
# What a native sees when it reaches for an exception here: three of the six exception entries - Throw, ThrowNew and
# ExceptionDescribe - are still refusals that name the entry, because nothing here constructs a throwable
# (docs/DECISIONS.md entries 368 and 369). ExceptionOccurred, ExceptionClear and ExceptionCheck answer, and the
# pending row measures them. Each refusal is measured from the native's side, one child per entry, in
# crates/native/tests/jni_exceptions.rs.
set -u
out=$(cargo test -p anyandroid-native --test jni_exceptions 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni exceptions: a native that reached for an exception was not told which entry it called"
  exit 1
}
echo "shim jni exceptions: Throw, ThrowNew and ExceptionDescribe each stop the native by index and name; ExceptionOccurred, ExceptionClear and ExceptionCheck answer, and the pending row measures them"
