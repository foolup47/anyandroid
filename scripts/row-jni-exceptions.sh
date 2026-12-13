#!/bin/bash
# What a native sees when it reaches for an exception here: this environment has no exception state, so the six
# entries that report, clear or raise one are refusals that name the entry (docs/DECISIONS.md entry 368). Each is
# measured from the native's side, one child per entry, in crates/native/tests/jni_exceptions.rs.
set -u
out=$(cargo test -p anyandroid-native --test jni_exceptions 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni exceptions: a native that reached for an exception was not told which entry it called"
  exit 1
}
echo "shim jni exceptions: Throw, ThrowNew, ExceptionOccurred, ExceptionDescribe, ExceptionClear and ExceptionCheck each stop the native by index and name, because this environment has no exception state"
