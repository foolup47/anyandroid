#!/usr/bin/env bash
# Rung B4, second slice: conversions, compare, select, square root, the round-to-integral family, and the four rounding modes
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 169).
#
# Same shape as rungs B1 and B2: one blob of AArch64 code assembled once, run by the interpreter in
# crates/arm64 and by the oracle at the same addresses, every register and the condition flags compared case
# by case. Each case carries its result out of the FP register file with `fmov x0, d2` or `fmov w0, s2`, so
# the comparison is on the exact bits the operation produced rather than on a decimal rendering of them.
#
# The values are chosen for what a host's own arithmetic would get wrong: a signaling NaN against a quiet one
# with different payloads, the smallest denormal, negative zero, a division by zero, and a quotient whose last
# bit is the whole point. Every one of them is compared against the oracle, not against a constant.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592). The
# helper carries the pins, the staging and the provenance assertions, and prints each only after it has run.
cd "$(dirname "$0")/.."
# This host keeps its LLVM in $HOME/llvm; CI installs clang and LLVM on the path instead.
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b4b
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b4b/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b4b: $pins_line"
  exit 1
fi
echo "arm64 b4b: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_CC_ARGS=()
  FIXTURE_ORACLE_ARGS=()
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b4b/cases.s); then
    echo "arm64 b4b: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b4b: /'
else
  echo "arm64 b4b: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b4b: live oracle against the committed golden: NOT RUN, this host has no AArch64 assembler and no oracle"
fi
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b4b: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

required="cmp cvtzu fcvt frint scvtf sel sqrt ucvtf cvtz"
groups=$(grep '^case_' "$work/ours.txt" | awk '{print $1}' | cut -d_ -f2 | sort -u | tr '\n' ' ')
missing=""
for g in $required; do
  case " $groups " in *" $g "*) ;; *) missing="$missing $g" ;; esac
done
echo "arm64 b4b: $(grep -c '^case_' "$work/ours.txt") cases, groups covered: $groups($(echo $groups | wc -w) of $(echo $required | wc -w))"
if [ -n "$missing" ]; then
  echo "arm64 b4b: no case covers:$missing"
  exit 1
fi

if ! accounting=$(fixture_case_accounting fixtures/arm64/b4b/cases.s "$work/oracle.txt" "$work/ours.txt"); then
  echo "arm64 b4b: $accounting"
  exit 1
fi
printf '%s\n' "$accounting" | sed 's/^/arm64 b4b: /'
if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b4b: assertions - interpreter against the committed golden: RAN and agreed, every case"
else
  echo "arm64 b4b: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
