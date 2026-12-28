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
# A global issued on the loading thread and used on the guest's own thread, and one issued there and used here
# (docs/DECISIONS.md entry 829): the clause a global reference surviving its thread has to be measured by.
crossed=$(run --global-across)
printf '%s\n' "$crossed" | grep -E 'jni-guest: the global|the exported call answered' | sed 's/^/  /'
if ! grep -qF 'the global references crossed' <<<"$crossed"; then
  echo "jni guest fixture: a global reference did not cross between the loading thread and the guest thread"
  fail=1
fi
# The local reference a guest frees itself, and the use of it afterwards (docs/DECISIONS.md entry 791). The positive run
# issues two locals and deletes both, so the environment holds what it held; the negative run deletes one and promotes it,
# which must be refused by name. The refusal is what proves the delete reached the table: an equal count alone would also
# be printed by a guest that issued nothing.
freed=$(run --free)
printf '%s\n' "$freed" | grep -E 'jni-guest: (the exported call|references live)' | sed 's/^/  /'
if ! grep -qF 'the exported call answered 0' <<<"$freed"; then
  echo "jni guest fixture: a guest that frees its own local references did not complete"
  fail=1
fi
before=$(sed -n 's/.*references live before the call: \([0-9]*\)$/\1/p' <<<"$freed" | tail -1)
after=$(sed -n 's/.*references live after the call: \([0-9]*\)$/\1/p' <<<"$freed" | tail -1)
if [ -z "$before" ] || [ -z "$after" ]; then
  echo "jni guest fixture: the run that frees a local printed no reference count, so nothing says what it left behind"
  fail=1
elif [ "$before" != "$after" ]; then
  echo "jni guest fixture: the guest issued and deleted the same number of references and the count moved from $before to $after"
  fail=1
fi
freed_use=$(run --freed-use)
printf '%s\n' "$freed_use" | grep -E 'jni: ' | sed 's/^/  /'
if ! grep -qF 'was deleted or freed with its frame' <<<"$freed_use"; then
  echo "jni guest fixture: a local reference used after the guest deleted it was not refused"
  fail=1
fi
# A native thread the guest creates, attaching through the JavaVM, calling back into Java, and the local reference of one
# thread offered to another (docs/DECISIONS.md entry 792). The first is the clause's positive half; the second is the
# plan's own "proves it did not" side, and the refusal has to name the environment rather than resolve the index.
threaded=$(run --thread)
printf '%s\n' "$threaded" | grep -E 'jni-guest: (the exported call|the guest made)' | sed 's/^/  /'
if ! grep -qF 'the exported call answered 0' <<<"$threaded"; then
  echo "jni guest fixture: the guest's own thread did not attach and call back"
  fail=1
fi
if [ "$(grep -cF 'the guest made 2 static call(s)' <<<"$threaded")" -ne 1 ]; then
  echo "jni guest fixture: the guest's thread did not make its call back into Java"
  fail=1
fi
foreign=$(run --foreign-local)
printf '%s\n' "$foreign" | grep -E 'jni: ' | sed 's/^/  /'
if ! grep -qF 'was issued by another environment' <<<"$foreign"; then
  echo "jni guest fixture: a local reference from one thread was not refused on another"
  fail=1
fi
if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "jni guest fixture: a guest of our own calls back through the tables, raises and clears its own exception, frees a local reference and has the use of it refused, attaches a thread it created and calls back from it, and has one thread's local reference refused on another"
