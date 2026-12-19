#!/bin/bash
# The reproducer's detector, exercised on purpose (docs/DECISIONS.md entry 602).
#
# The probe has never been seen firing: no run in the record carries `guard: RESULT FAIL`, and its own output on a host
# that is not Windows can only ever be "did not reproduce", because the guard row counts a wrong-phase repeat inside a
# `cfg!(windows)` block. Those are two different silences, and this script separates them: it proves the detector fires on
# an output that says the row failed, so a quiet probe is a statement about the condition rather than about the grep.
#
#   scripts/row-guard-null-repro-detector.sh   -> exits 0 only if a failing output is classified as reproduced
set -u
cd "$(dirname "$0")/.." || exit 1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

printf 'guard guard_null: repeats: faulted with the base live 5; phases: prologue 0, body 5, epilogue 0\nguard: RESULT PASS\n' > "$work/pass.log"
printf 'guard guard_null: repeats: faulted with the base lost 1, faulted with the base live 4; phases: prologue 1, body 4, epilogue 0\nguard: RESULT FAIL\n' > "$work/fail.log"
# The line arrives with a trailing carriage return on a Windows host, and the detector matches on the prefix for exactly
# that reason (entry 589): this file is the same failing output with CRLF line endings.
printf 'guard guard_null: repeats: faulted with the base lost 1\nguard: RESULT FAIL\r\n' > "$work/crlf.log"

status=0
if bash scripts/row-guard-null-repro.sh --classify "$work/fail.log" >"$work/a.log" 2>&1; then
  echo "detector: a failing output is classified as reproduced: $(tail -1 "$work/a.log")"
else
  echo "FAILED: the detector did not fire on an output that carries 'guard: RESULT FAIL'"
  status=1
fi
if bash scripts/row-guard-null-repro.sh --classify "$work/pass.log" >"$work/b.log" 2>&1; then
  echo "FAILED: the detector fired on an output that says PASS"
  status=1
else
  echo "detector: a passing output is not: $(tail -1 "$work/b.log")"
fi
if bash scripts/row-guard-null-repro.sh --classify "$work/crlf.log" >"$work/c.log" 2>&1; then
  echo "detector: a failing line with a carriage return still fires: $(tail -1 "$work/c.log")"
else
  echo "FAILED: a carriage return silenced the detector"
  status=1
fi

if [ "$status" -eq 0 ]; then
  echo "detector: it fires on a failing output and not on a passing one, so a quiet probe is a statement about the condition"
fi
exit "$status"
