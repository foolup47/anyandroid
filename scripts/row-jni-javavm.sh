#!/bin/bash
# The JavaVM interface table: its length and every entry's name from the pinned header's struct JNIInvokeInterface
# (scripts/jni-table.py checks the generated file), and what a native sees when it reaches one of them, measured from
# the native's side in crates/native/tests/jni_javavm.rs (docs/DECISIONS.md entry 371).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
python3 scripts/jni-table.py || { echo "shim jni javavm: the JavaVM table disagrees with the header"; exit 1; }
tmp=$(mktemp)
python3 scripts/jni-table.py --emit-vm "$tmp" >/dev/null || { echo "shim jni javavm: the JavaVM refusals could not be generated"; exit 1; }
# A box without rustfmt cannot do this comparison; the checker above already compares every name against the header, so
# the row says the second check was skipped rather than failing for a missing toolchain or passing silently.
if command -v rustfmt >/dev/null 2>&1; then
  rustfmt --edition 2021 "$tmp" || { echo "shim jni javavm: the generated JavaVM refusals do not parse"; exit 1; }
else
  echo "shim jni javavm: no rustfmt on this box, so the regenerate-and-diff check is skipped; scripts/jni-table.py checked every name against the header"
  rm -f "$tmp"
  tmp=""
fi
if [ -n "$tmp" ] && ! diff -q "$tmp" crates/native/src/jnivm_refusals.rs >/dev/null; then
  diff "$tmp" crates/native/src/jnivm_refusals.rs | head -10
  rm -f "$tmp"
  echo "shim jni javavm: the checked-in JavaVM refusals are not what the header produces"
  exit 1
fi
[ -z "$tmp" ] || rm -f "$tmp"
out=$(cargo test -p anyandroid-native --test jni_javavm 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni javavm: a native that reached the JavaVM table was not told which entry it called"
  exit 1
}
echo "shim jni javavm: 8 entries from the header, DestroyJavaVM and AttachCurrentThreadAsDaemon refuse by index and name, and AttachCurrentThread, DetachCurrentThread and GetEnv answer"
