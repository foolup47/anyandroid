#!/bin/bash
# A probe, not a gate row: what the pinned Dolphin object sees when it is handed this tree's own JNI environment
# instead of the example's private stubs. The row `--example jni` measures a value coming back through the example's
# table; this measures the guest against the environment A3 built (docs/DECISIONS.md entry 375).
#
# It is expected to stop, and the stop is the measurement: the trace names the first entry the object needed and this
# environment does not answer. It is not in scripts/gate.sh because a knowingly red probe is not a gate row.
set -u
# The heap the measurement was taken against, recorded with the frontier: a completion under one heap says nothing about
# another, so the line names it (docs/DECISIONS.md entry 380). The name carries what the heap does not check, because a
# reader of the line alone would otherwise take the lookup for a strict one: `nosig` is that this heap resolves a method
# by name and does not check its signature against the dex (docs/DECISIONS.md entry 390).
heap=${AA_JNI_HEAP:-example-heap-nosig}
object=target/android-object/libmain.so
for f in "$object" target/android-object/classes.dex target/android-object/classes2.dex; do
  [ -f "$f" ] || { echo "probe jni guest environment: $f is not fetched; run scripts/android-object.sh"; exit 2; }
done
out=$(AA_JNI_ENV_TABLE=1 AA_JNI_TRACE=1 cargo run -q -p anyandroid-native --example jni -- \
  "$object" target/android-object/classes.dex target/android-object/classes2.dex 2>&1)
printf '%s\n' "$out" | grep -E 'jni trace|jni: a native' || true
# A run that printed neither a trace line nor a JNI_OnLoad return did not measure anything - a missing cargo, a build
# error, a missing object - and the stop below must not report that as "the guest reached no unanswered entry"
# (docs/DECISIONS.md entry 386).
if ! grep -qE 'jni trace|JNI_OnLoad returned' <<<"$out"; then
  echo "probe jni guest environment: the run printed no jni trace line and no JNI_OnLoad return, so nothing was measured; its last line is: $(printf '%s\n' "$out" | tail -1)"
  exit 1
fi
first=$(printf '%s\n' "$out" | sed -n 's/.*jni trace: the guest stopped at entry \([0-9]*\) (\(.*\)).*/\1 \2/p' | head -1)
if [ -z "$first" ]; then
  # No refusal: the guest got through the call with a heap behind the environment. That is the frontier's fourth
  # state, and the file records it - but only with the value JNI_OnLoad answered, because a VM reads a negative return
  # as a failed load and unloads the library, so a completion without a version is not a completion
  # (docs/DECISIONS.md entry 386).
  # The probe prints the child's stdout with a `  | ` marker in front of each line, so the value is read past it: a
  # pattern anchored at the start of the line found nothing and reported a missing version for a run that printed one
  # (docs/DECISIONS.md entry 391).
  onload=$(printf '%s\n' "$out" | sed -n 's/.*JNI_OnLoad returned \(-\{0,1\}[0-9][0-9]*\)$/\1/p' | head -1)
  if [ -z "$onload" ]; then
    echo "probe jni guest environment: the guest reached no unanswered entry but printed no JNI_OnLoad return, so there is no version to record against $heap"
    exit 1
  fi
  if [ "$onload" -lt 0 ]; then
    echo "probe jni guest environment: the guest reached no unanswered entry but JNI_OnLoad answered $onload, which a VM reads as a failed load; that is not a completion against $heap"
    exit 1
  fi
  version=$(printf '0x%x' "$onload")
  echo "probe jni guest environment: the guest reached no unanswered entry; the call completed against $heap with JNI_OnLoad=$version"
  echo "none - completed $heap JNI_OnLoad=$version"
  exit 0
fi
# The reason, as a third field: a stop can be a refusal for an entry this environment does not answer, or an entry it
# answers that cannot run without a heap. The file records which, so a change of cause is a diff too.
if grep -q 'needs an object heap' <<<"$out"; then
  reason=no-heap
elif grep -q 'resolved no class for' <<<"$out"; then
  reason=not-in-dex
elif grep -q 'resolves no static methods' <<<"$out"; then
  # The entry is answered and the heap did not look: that is not the same stop as an entry this environment refuses,
  # and the file records which (docs/DECISIONS.md entry 388).
  reason=no-methods
else
  reason=not-implemented
fi
echo "probe jni guest environment: the guest's first call through this environment is entry $first, stopped because $reason against $heap"
echo "$first $reason $heap"
