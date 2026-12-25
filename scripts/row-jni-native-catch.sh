#!/usr/bin/env bash
# An exception raised natively, on the other side of the crossing: what a native sees when a class is missing, and whether
# a Java `catch` sees what a native raised.
#
# Why it exists: the guest in fixtures/jni-guest/guest.c raises into an environment that records - the pending exception is
# something the guest checks and clears - so nothing in this tree had Java on the other side. The two halves here are
# fixtures/jni-catch/catch.c, built from source, and the DEX that crates/vm/examples/catch_dex.rs writes with this tree's
# own builder, so no javac and no D8 are needed. The run goes through the CLI with the library loaded, which is the path a
# native called from Java actually takes.
#
# Two observations, each printed by the fixture itself:
#   missing   a native asks for a class this VM cannot name. It must be answered NULL, with an exception pending and that
#             exception there to be had: the guest's own answer is 0 when all three hold, and 1, 2 or 3 name the step that
#             was wrong. This is the first row in the tree where a native sees a pending exception at all.
#   catch     a native raises a RuntimeException inside a Java `try`. The handler prints `caught`; the path taken when
#             nothing was raised prints `not caught`.
#
# `catch` is a FRONTIER observation, not a passing one: today the environment raises and the VM does not pick it up, so the
# Java method runs on past the call and prints `not caught`. The row asserts exactly that, so it is green while it measures
# the state of the tree and cannot go quietly stale: the cut that makes the VM read the pending exception after the call
# prints `caught`, and this row then fails until it is flipped. What the clause needs is the flip, and the row is the thing
# that will say so.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
work=target/jni-native-catch
mkdir -p "$work"
if ! command -v cc >/dev/null 2>&1; then
  echo "native catch: no cc on PATH, so the fixture cannot be built and nothing is measured"
  exit 1
fi
cc -shared -fPIC -nostdlib -o "$work/catch.so" fixtures/jni-catch/catch.c
echo "native catch: built $work/catch.so ($(stat -c %s "$work/catch.so") bytes) from fixtures/jni-catch/catch.c"
cargo run -q -p anyandroid-vm --example catch_dex -- "$work/classes.dex"

run() {
  local class=$1
  local log=$2
  local status=0
  cargo run -q -p anyandroid-cli -- run-dex --native-library "$work/catch.so" "$work/classes.dex" "$class" \
    > "$log" 2>&1 || status=$?
  sed 's/^/  /' "$log" >&2
  printf '%s' "$status"
}

status=$(run 'Lanyandroid/fixture/Missing;' "$work/missing.txt")
[ "$status" = 0 ] || {
  echo "native catch: the missing-class run ended with status $status instead of answering, so the environment ended the process rather than raising"
  exit 1
}
grep -qF 'the heap resolved no class for java/lang/ThisClassDoesNotExist' "$work/missing.txt" || {
  echo "native catch: FindClass for a name this VM cannot resolve did not say which name it could not resolve"
  exit 1
}
last=$(tail -1 "$work/missing.txt")
grep -qx '0' <<< "$last" || {
  echo "native catch: a native asking for a class that does not exist did not get NULL with an exception pending and available; the guest answered $(tail -1 "$work/missing.txt")"
  exit 1
}
echo "native catch: a native asking for a class this VM cannot name is answered NULL, with NoClassDefFoundError pending and available to it"

status=$(run 'Lanyandroid/fixture/Catcher;' "$work/catch.txt")
[ "$status" = 0 ] || {
  echo "native catch: the catch run ended with status $status, so the Java method did not run to its end"
  exit 1
}
if grep -qx 'caught' "$work/catch.txt"; then
  echo "native catch: the Java handler was entered, so the pending exception now reaches Java and this frontier observation has to be flipped to require exactly that"
  exit 1
fi
grep -qx 'not caught' "$work/catch.txt" || {
  echo "native catch: the catch run printed neither line, so nothing is measured"
  exit 1
}
echo "native catch: the native raised and the Java method did not enter its catch - it printed 'not caught', which is the state this row measures until the VM reads the pending exception after the call"
