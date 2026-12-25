#!/usr/bin/env bash
# An exception raised natively, on the other side of the crossing: what a native sees when a class is missing, whether a
# Java `catch` sees what a native raised, whether a cleared exception stays cleared, and what an uncaught one reports.
#
# Why it exists: the guest in fixtures/jni-guest/guest.c raises into an environment that records - the pending exception is
# something the guest checks and clears - so nothing in this tree had Java on the other side. The two halves here are
# fixtures/jni-catch/catch.c, built from source, and the DEX that crates/vm/examples/catch_dex.rs writes with this tree's
# own builder, so no javac and no D8 are needed. The run goes through the CLI with the library loaded, which is the path a
# native called from Java actually takes.
#
# Five observations, each printed by the fixture itself:
#   missing    a native asks for a class this VM cannot name. The environment answers NULL with a NoClassDefFoundError
#              pending and available to the guest, and because the guest returns with it still pending the VM delivers it:
#              the run ends uncaught, naming the class it could not resolve. A guest that had been handed a Class object
#              for a name that does not exist would print its own step number instead and exit 0.
#   catch      a native raises a RuntimeException inside a Java `try`. The handler prints `caught`; the path taken when
#              nothing was raised prints `not caught`.
#   cleared    a native raises, checks, clears and returns. Java must see nothing: the run prints `cleared`, and the
#              handler that would print `caught a cleared exception` must not run.
#   uncaught   a native raises where nothing catches it. The throwable has to leave the invoke as an uncaught exception
#              carrying the class and the message the guest chose.
#   control    Java raises an ArithmeticException itself, so the uncaught report of an exception raised natively can be
#              compared with the report of one raised in Java code rather than only asserted.
#
# The `catch` observation was a FRONTIER row until the pickup landed: it required `not caught` and failed if the handler
# was entered, so it could not go quietly stale. The pickup in `call_java_native` is what changed it, and this row was
# flipped with it - the assertion is the proof, so the flip is a change to this assertion and not its removal.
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

# Runs one entry class and leaves its log at $2; prints the exit status and nothing else, so a caller can compare it.
run() {
  local class=$1
  local log=$2
  local status=0
  cargo run -q -p anyandroid-cli -- run-dex --native-library "$work/catch.so" "$work/classes.dex" "$class" \
    > "$log" 2>&1 || status=$?
  printf '%s' "$status"
}

show() {
  sed 's/^/  /' "$1" >&2
}

# The last line of a log, which is the line the CLI ends a run with.
last_line() {
  tail -n 1 "$1"
}

status=$(run 'Lanyandroid/fixture/Missing;' "$work/missing.txt")
show "$work/missing.txt"
[ "$status" = 1 ] || {
  echo "native catch: the missing-class run ended with status $status instead of delivering the exception the environment raised"
  exit 1
}
missing_last=$(last_line "$work/missing.txt")
grep -qx 'vm error: uncaught java.lang.NoClassDefFoundError: FindClass: the heap resolved no class for java/lang/ThisClassDoesNotExist' <<< "$missing_last" || {
  echo "native catch: a native asking for a class this VM cannot name did not end uncaught naming the class it could not resolve; the last line was: $missing_last"
  exit 1
}
# The wrong answers are still visible, and that is what keeps this observation an observation. The guest answers 1 when it
# was handed a Class object for a name that does not exist, 2 when it was answered NULL with nothing pending, and 3 when
# something was pending but ExceptionOccurred gave it nothing; in all three the invoke returns, the answer is printed, and
# the run exits 0. Only the right answer leaves the exception pending and so is never printed - it is delivered instead.
for wrong in 1 2 3 4; do
  if grep -qx "$wrong" "$work/missing.txt"; then
    echo "native catch: the guest answered $wrong, so the environment did not answer NULL with an exception pending and available: it is printing its own step number instead of leaving the exception to be delivered"
    exit 1
  fi
done
echo "native catch: a native asking for a class this VM cannot name is answered NULL with NoClassDefFoundError pending, and the VM delivers it uncaught - no step number from the guest is printed, which is what separates this from a Class object handed out for a name that does not exist"

status=$(run 'Lanyandroid/fixture/Catcher;' "$work/catch.txt")
show "$work/catch.txt"
[ "$status" = 0 ] || {
  echo "native catch: the catch run ended with status $status, so the Java method did not run to its end"
  exit 1
}
grep -qx 'caught' "$work/catch.txt" || {
  echo "native catch: the native raised inside a Java try and the Java handler was not entered; the run printed: $(last_line "$work/catch.txt")"
  exit 1
}
if grep -qx 'not caught' "$work/catch.txt"; then
  echo "native catch: the handler was entered and the path that runs when nothing was raised also ran, so the exception was delivered and execution continued past the invoke"
  exit 1
fi
echo "native catch: an exception raised natively is caught by the Java method that called the native, and the handler is where execution continues"

status=$(run 'Lanyandroid/fixture/Cleared;' "$work/cleared.txt")
show "$work/cleared.txt"
[ "$status" = 0 ] || {
  echo "native catch: the cleared run ended with status $status, so an exception the guest cleared was delivered"
  exit 1
}
grep -qx 'cleared' "$work/cleared.txt" || {
  echo "native catch: the cleared run did not print the line it prints when no exception is delivered"
  exit 1
}
if grep -qx 'caught a cleared exception' "$work/cleared.txt"; then
  echo "native catch: an exception the guest raised and then cleared was delivered to Java, so the pickup is not reading the environment's own answer"
  exit 1
fi
echo "native catch: an exception the guest raised and cleared itself is not delivered, because the environment's pending exception is the only source of truth and it was read once, after the call"

status=$(run 'Lanyandroid/fixture/Uncaught;' "$work/uncaught.txt")
show "$work/uncaught.txt"
[ "$status" = 1 ] || {
  echo "native catch: the uncaught run ended with status $status instead of reporting an uncaught exception"
  exit 1
}
uncaught_last=$(last_line "$work/uncaught.txt")
grep -qx 'vm error: uncaught java.lang.RuntimeException: raised by the native' <<< "$uncaught_last" || {
  echo "native catch: an exception raised natively where nothing catches it did not report the class and message the guest chose; the last line was: $uncaught_last"
  exit 1
}
echo "native catch: an exception raised natively that nothing catches leaves the invoke uncaught, with the class and the message the guest chose"

status=$(run 'Lanyandroid/fixture/Control;' "$work/control.txt")
show "$work/control.txt"
[ "$status" = 1 ] || {
  echo "native catch: the control run ended with status $status instead of reporting an uncaught exception"
  exit 1
}
control_last=$(last_line "$work/control.txt")
grep -qx 'vm error: uncaught java.lang.ArithmeticException: divide by zero' <<< "$control_last" || {
  echo "native catch: the exception Java raised itself was not reported the way the VM reports an uncaught exception; the last line was: $control_last"
  exit 1
}
case "$uncaught_last" in
  "vm error: uncaught "*": "*)
    ;;
  *)
    echo "native catch: the uncaught report of the native's exception is not shaped like the report of Java's: $uncaught_last"
    exit 1
    ;;
esac
echo "native catch: the report of an exception raised natively has the same shape as the report of one raised in Java - class, colon, message - so the native's exception is a Java throwable and not a message about one"
