#!/usr/bin/env bash
# The reproducer for the lost base (docs/DECISIONS.md entry 558).
#
# The value row faulted once in the epilogue of a call-free function with %fs reading zero, and the probe job's
# guard_null row failed once the same evening with the same signature - "faulted with the base lost 1, faulted with
# the base live 4" - while its other four repeats printed the real base. One failure in five, in a row that runs in
# seconds, is a reproducer we can hold still; the hash that fails at a chunk we cannot choose is not.
#
# So this runs the guard row in a loop and stops at the first attempt whose output says a repeat landed outside its
# expected class. That attempt's output is the evidence: the child now prints, for every repeat, its own repeat
# index, the operating system's thread id and the %fs base at entry, and the parent prints a mismatched repeat's
# whole output rather than only its fault lines. The handler's line supplies the base at the fault, so the two
# bracket the call.
#
# A loop that reaches its cap without a failure FAILS. That is the point: "the reproducer did not reproduce in N
# attempts" is a result, and a script that exits 0 on it would be the check-that-cannot-fail defect again.
#
# Usage: bash scripts/row-guard-null-repro.sh [attempts] [object]
#   attempts  default 40; each attempt is the whole five-function row, five repeats per function
#   object    default target/native-fixture/libguardfixture.so
#
# Host: this row only asserts the Windows classes on Windows. On a host whose C library owns %fs the row never
# writes the register, so a lost base cannot appear and the cap will be reached - which this script reports as a
# failure, because on that host the reproducer cannot run at all. Run it on the Windows runner.
set -u
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."

# The condition this probe exists to create is a repeat faulting in a phase the row does not promise, and the example
# only counts those on Windows: `phase_faults` is incremented inside a `cfg!(windows)` block, so on any other host the
# row cannot print `guard: RESULT FAIL` however many attempts are run. A probe that burns its attempts on such a host and
# reports "did not reproduce" is a check that cannot fail for the reason it names, so it says which host it needs instead
# (docs/DECISIONS.md entry 602). ANYANDROID_PLATFORM overrides the detection, as everywhere else.


# The detector, in one place so it can be exercised on its own: `--classify <file>` answers whether that output says the
# row failed. The probe's own loop calls it for every attempt.
classify() {
  grep -q '^guard: RESULT FAIL' "$1"
}

if [ "${1:-}" = "--classify" ]; then
  if [ -z "${2:-}" ] || [ ! -f "$2" ]; then
    echo "guard-null-repro: --classify needs a file to read" >&2
    exit 2
  fi
  if classify "$2"; then
    echo "guard-null-repro: classify: REPRODUCED, the file carries 'guard: RESULT FAIL'"
    exit 0
  fi
  echo "guard-null-repro: classify: not reproduced, the file carries no 'guard: RESULT FAIL'"
  exit 1
fi

case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*) ;;
  *)
    echo "guard-null-repro: skipped, the condition this probe reproduces is a repeat faulting in an unpromised phase, which the guard row only counts on Windows where a lost %fs base can appear - this host is $platform"
    exit 0
    ;;
esac

attempts=${1:-40}
object=${2:-target/native-fixture/libguardfixture.so}
out=$(mktemp -t guard-null-repro.XXXXXX.log)
trap 'rm -f "$out"' EXIT

if [ ! -f "$object" ]; then
  echo "the object $object is not there, so this reproducer cannot run: build it with scripts/native-fixture.sh" >&2
  exit 1
fi

echo "guard_null reproducer: up to $attempts attempts of the guard row against $object"
echo "host: $(uname -s) $(uname -m)"

attempt=1
while [ "$attempt" -le "$attempts" ]; do
  cargo run -q -p anyandroid-native --example guard -- "$object" >"$out" 2>&1
  rc=$?
  null_line=$(grep -m1 '^guard guard_null: repeats:' "$out" || true)
  echo "attempt $attempt: exit $rc; ${null_line:-no guard_null tally line in this attempt}"
  # The row prints one machine-readable line for its verdict, and this matches that token rather than an English sentence:
  # 586 changed the sentence and left this detector matching a string that no longer existed, so a DID NOT REPRODUCE from
  # here meant nothing (docs/DECISIONS.md entry 588).
  # Matched on its prefix deliberately, with no end anchor: a line that arrives with a trailing carriage return would stop
  # matching an anchored pattern, and a detector that goes quiet is reported as "did not reproduce" (entry 589).
  if classify "$out"; then
    echo "REPRODUCED on attempt $attempt of $attempts: the guard row printed 'guard: RESULT FAIL'."
    echo "--- the failing attempt's whole output, which now carries the failing repeat's child output ---"
    cat "$out"
    echo "--- end of the failing attempt ---"
    grep -n 'landed in .* where .* was expected' "$out" | sed 's/^/the mismatch: /'
    grep -n '^repeat [0-9]*: at entry, thread id' "$out" | sed 's/^/entry readings: /'
    grep -n 'jni: fault:' "$out" | sed 's/^/the fault: /'
    exit 0
  fi
  attempt=$((attempt + 1))
done

echo "DID NOT REPRODUCE: $attempts attempts of the guard row, and none printed 'guard: RESULT FAIL'." >&2
echo "That is a result, not a pass. Either the failure is rarer than one in five, or this host never writes %fs" >&2
echo "and the reproducer cannot run here at all. Raise the attempt count or run it on the Windows runner." >&2
exit 1
