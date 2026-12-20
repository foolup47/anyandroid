#!/bin/bash
# The guest of our own: built here from fixtures/jni-guest/guest.c, loaded through the same loader and the same tables as
# the released object, entered at JNI_OnLoad and at its exported entry point.
#
# Why it exists: the released object reaches no static call from any export (docs/DECISIONS.md entry 395), so a call back
# into Java cannot be observed through it. This fixture can, and it is a fixture - the Dolphin row remains the evidence
# that a real released object loads and is driven (docs/DECISIONS.md entry 396).
#
# Three runs, each in its own process: the call that succeeds, a call whose argument does not match the signature, and a
# call made with an exception pending. The first must print the call and the text; the other two must refuse, and each
# refusal is a line this row reads.
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
out=target/jni-guest
mkdir -p "$out"
if ! command -v cc >/dev/null 2>&1; then
  echo "jni guest fixture: no cc on PATH, so the fixture cannot be built and nothing is measured"
  exit 1
fi
if ! cc -shared -fPIC -nostdlib -o "$out/guest.so" fixtures/jni-guest/guest.c; then
  echo "jni guest fixture: the fixture did not compile"
  exit 1
fi
echo "jni guest fixture: built $out/guest.so ($(stat -c %s "$out/guest.so") bytes) from fixtures/jni-guest/guest.c"
run() {
  local mode=$1
  cargo run -q -p anyandroid-native --example jni_guest -- "$out/guest.so" $mode 2>&1
}
fail=0
happy=$(run "")
printf '%s\n' "$happy" | grep -E 'jni-guest:|jni: ' | sed 's/^/  /'
for want in "JNI_OnLoad returned 65542" "the exported call answered 0" "the guest made 2 static call(s)" \
  'argument read back through GetStringLength and GetStringUTFChars: 6 UTF-16 unit(s), "called"'; do
  if ! grep -qF "$want" <<<"$happy"; then
    echo "jni guest fixture: the successful call did not print: $want"
    fail=1
  fi
done
mismatch=$(run --mismatch)
printf '%s\n' "$mismatch" | grep -E 'jni: ' | sed 's/^/  /'
if ! grep -qF 'an object was passed where the signature declares an int' <<<"$mismatch"; then
  echo "jni guest fixture: a call whose argument does not match the signature was not refused"
  fail=1
fi
pending=$(run --pending)
printf '%s\n' "$pending" | grep -E 'jni: ' | sed 's/^/  /'
if ! grep -qF 'was called with exception reference 1 pending' <<<"$pending"; then
  echo "jni guest fixture: a call made with an exception pending was not refused"
  fail=1
fi
# The guest raises through ThrowNew and then calls an entry outside the safe set: that call must be refused while the
# exception is pending (docs/DECISIONS.md entry 397).
raise_out=$(run --raise)
printf '%s\n' "$raise_out" | grep -E 'jni: ' | sed 's/^/  /'
if ! grep -qF 'was called with exception reference' <<<"$raise_out"; then
  echo "jni guest fixture: a guest that raised an exception was not refused at its next unsafe entry"
  fail=1
fi
# The guest raises, sees the exception, clears it and carries on: the call after the clear must be delivered.
cleared=$(run --raise-clear)
printf '%s\n' "$cleared" | grep -E 'jni-guest: the guest made|read back' | sed 's/^/  /'
if ! grep -qF 'the guest made 2 static call(s)' <<<"$cleared"; then
  echo "jni guest fixture: a guest that cleared its own exception did not go on to make its call"
  fail=1
fi
if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "jni guest fixture: a guest of our own calls back through the tables, raises and clears its own exception, and every failure side refuses"
