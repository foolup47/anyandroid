#!/bin/bash
# The JavaVM interface table: its length and every entry's name from the pinned header's struct JNIInvokeInterface
# (scripts/jni-table.py checks the generated file), and what a native sees when it reaches one of them, measured from
# the native's side in crates/native/tests/jni_javavm.rs (docs/DECISIONS.md entry 371).
set -u
python3 scripts/jni-table.py || { echo "shim jni javavm: the JavaVM table disagrees with the header"; exit 1; }
tmp=$(mktemp)
python3 scripts/jni-table.py --emit-vm "$tmp" >/dev/null || { echo "shim jni javavm: the JavaVM refusals could not be generated"; exit 1; }
rustfmt --edition 2021 "$tmp" || { echo "shim jni javavm: the generated JavaVM refusals do not parse"; exit 1; }
if ! diff -q "$tmp" crates/native/src/jnivm_refusals.rs >/dev/null; then
  diff "$tmp" crates/native/src/jnivm_refusals.rs | head -10
  rm -f "$tmp"
  echo "shim jni javavm: the checked-in JavaVM refusals are not what the header produces"
  exit 1
fi
rm -f "$tmp"
out=$(cargo test -p anyandroid-native --test jni_javavm 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni javavm: a native that reached the JavaVM table was not told which entry it called"
  exit 1
}
echo "shim jni javavm: 8 entries from the header, every one a refusal that names its index and name, and AttachCurrentThread is one of them"
