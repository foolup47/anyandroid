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
# What this row is for, since the two readings are easy to confuse and one of them was wrong for a while (entry 603):
# it detects the flake coming back. A reproduction is the failure and reds the job; reaching the cap without one is the
# good news, and is green with the attempt count and the probability of that many clean attempts printed as the evidence
# it is. It used to be the other way round - "prove the guard row can fail", where no reproduction failed - which was
# right while the flake was live and became a permanently red row once it stopped, which is how continue-on-error got
# attached to it and how a reproduction came to be green in every job. Whether the detector can fire at all is answered
# deterministically by scripts/row-guard-null-repro-detector.sh, which is a better proof than a flake hunt.
#
# Usage: bash scripts/row-guard-null-repro.sh [attempts] [object]
#   attempts  default 40; each attempt is the whole five-function row, five repeats per function
#   object    default target/native-fixture/libguardfixture.so
#
# Host: the condition this probe looks for can only appear on a Windows host, where the guard row counts a repeat
# faulting in a phase it does not promise. On any other host the row skips by name rather than reaching the cap and
# reporting a "did not reproduce" over something that host cannot produce (entries 602 and 603).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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

# The verdict, in one place so a recorded output can be put through it: a reproduction reds, and it says what it saw.
judge() {
  out=$1
  attempt=$2
  if ! classify "$out"; then
    return 0
  fi
  if [ "${attempts:-0}" = "0" ]; then
    where="in the recorded replay"
  else
    where="on attempt $attempt of $attempts"
  fi
  echo "REPRODUCED $where: the guard row printed 'guard: RESULT FAIL'."
  echo "--- the failing attempt's whole output, which now carries the failing repeat's child output ---"
  cat "$out"
  echo "--- end of the failing attempt ---"
  grep -n 'landed in .* where .* was expected' "$out" | sed 's/^/the mismatch: /'
  grep -n '^repeat [0-9]*: at entry, thread id' "$out" | sed 's/^/entry readings: /'
  grep -n 'jni: fault:' "$out" | sed 's/^/the fault: /'
  echo "guard-null-repro: FAILED, the guard row faulted in a phase it does not promise $where, so the flake is back"
  exit 1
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

if [ "${1:-}" = "--replay" ]; then
  if [ -z "${2:-}" ] || [ ! -f "$2" ]; then
    echo "guard-null-repro: --replay needs a file to read" >&2
    exit 2
  fi
  attempts=0
  judge "$2" replay
  echo "guard-null-repro: replay of $2 carries no 'guard: RESULT FAIL', so it is not a reproduction"
  exit 0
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

# A missing object is the same condition on every host, so it gets the same verdict on every host. It used to be a failure
# here and a skip on Linux, because Linux skipped for its own reason a few lines above and Windows reached this check: one
# condition, two verdicts, and the Windows job red for a fixture another row builds (docs/DECISIONS.md entry 680). A row
# that cannot build what it reads says so and skips; the row that does build it reds if the build fails, and that red is
# the one a reader acts on.
# The fixture is built here if it is not already there. The gate registers the fixture build as a Linux step, and this row
# runs on Windows - so on the one host it exists for, the object was never built and the row could not pass inside the gate
# at all. A row that skips everywhere it runs is decorative, and this one passes in the job where the fixture does exist, so
# the answer is to build it rather than to skip: the same script the gate runs, and a failure of that build is named here
# with the compiler's own line rather than looking like a missing file (docs/DECISIONS.md entry 680).
if [ ! -f "$object" ]; then
  build=$(mktemp -t guard-null-repro-build.XXXXXX.log)
  if ! bash scripts/native-fixture.sh > "$build" 2>&1 || [ ! -f "$object" ]; then
    echo "guard-null-repro: FAILED: $object is not there and scripts/native-fixture.sh did not build it; its last lines:"
    tail -5 "$build"
    rm -f "$build"
    exit 1
  fi
  rm -f "$build"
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
  judge "$out" "$attempt"
  attempt=$((attempt + 1))
done

echo "NOT REPRODUCED: $attempts attempts of the guard row, and none printed 'guard: RESULT FAIL'."
python3 -c 'import sys; a = int(sys.argv[1]); p = 0.8 ** a; print("guard-null-repro: at the one-in-five rate entry 558 recorded, {} clean attempts have probability {:.6g}, {:.4g} percent".format(a, p, p * 100))' "$attempts"
echo "guard-null-repro: this is the good news and not a skipped check: the detector was shown firing by scripts/row-guard-null-repro-detector.sh, so a quiet probe is a statement about the condition"
exit 0
