#!/bin/bash
# A probe, not a gate row: what the pinned Dolphin object sees when it is handed this tree's own JNI environment
# instead of the example's private stubs. The row `--example jni` measures a value coming back through the example's
# table; this measures the guest against the environment A3 built (docs/DECISIONS.md entry 375).
#
# It is expected to stop, and the stop is the measurement: the trace names the first entry the object needed and this
# environment does not answer. It is not in scripts/gate.sh because a knowingly red probe is not a gate row.
set -u
# The heap the measurement was taken against, recorded with the frontier: a completion under one heap says nothing about
# another, so the line names it (docs/DECISIONS.md entry 380).
heap=${AA_JNI_HEAP:-example-heap}
object=target/android-object/libmain.so
for f in "$object" target/android-object/classes.dex target/android-object/classes2.dex; do
  [ -f "$f" ] || { echo "probe jni guest environment: $f is not fetched; run scripts/android-object.sh"; exit 2; }
done
out=$(AA_JNI_ENV_TABLE=1 AA_JNI_TRACE=1 cargo run -q -p anyandroid-native --example jni -- \
  "$object" target/android-object/classes.dex target/android-object/classes2.dex 2>&1)
printf '%s\n' "$out" | grep -E 'jni trace|jni: a native' || true
first=$(printf '%s\n' "$out" | sed -n 's/.*jni trace: the guest stopped at entry \([0-9]*\) (\(.*\)).*/\1 \2/p' | head -1)
if [ -z "$first" ]; then
  # No refusal: the guest got through the call with a heap behind the environment. That is the frontier's fourth
  # state and the file records it, so a later stop is a diff rather than a silence.
  echo "probe jni guest environment: the guest reached no unanswered entry; the call completed against $heap"
  echo "none - completed $heap"
  exit 0
fi
# The reason, as a third field: a stop can be a refusal for an entry this environment does not answer, or an entry it
# answers that cannot run without a heap. The file records which, so a change of cause is a diff too.
if grep -q 'needs an object heap' <<<"$out"; then
  reason=no-heap
elif grep -q 'resolved no class for' <<<"$out"; then
  reason=not-in-dex
else
  reason=not-implemented
fi
echo "probe jni guest environment: the guest's first call through this environment is entry $first, stopped because $reason against $heap"
echo "$first $reason $heap"
