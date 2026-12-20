#!/usr/bin/env bash
# Rung B2 of the ARM64 execution layer: the exclusives, the atomics and the barriers, compared case by case
# against the oracle (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 167).
#
# The shape is the one scripts/row-arm64-b1a.sh uses, on its own fixture and its own cold directory: one blob of
# AArch64 code assembled once, run by the interpreter in crates/arm64 and by the oracle at the same addresses,
# every register and the condition flags compared case by case, and a trap in the interpreter failing the row
# even when the oracle would have produced the same registers.
#
# Two things differ, both because of what this rung runs. The fixture is assembled for armv8.2-A, because the
# LSE atomics (LDADD, SWP, CAS) are not encodable for an older architecture. And the oracle is asked for its
# widest CPU model: the library's default model predates LSE and raises an undefined-instruction exception on
# those words, so the default would report the fixture as illegal rather than run it.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-591). The
# helper carries the pins, the staging and the provenance assertions, and prints each only after it has run.
cd "$(dirname "$0")/.."
# This host keeps its LLVM in $HOME/llvm; CI installs clang and LLVM on the path instead.
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b2
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b2/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b2: $pins_line"
  exit 1
fi
echo "arm64 b2: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  # The atomics need the widest CPU model the oracle offers, and the fixture is assembled for the same one.
  FIXTURE_CC_ARGS=(-march=armv8.2-a)
  FIXTURE_ORACLE_ARGS=(--cpu=max)
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b2/cases.s); then
    echo "arm64 b2: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b2: /'
else
  echo "arm64 b2: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b2: live oracle against the committed golden: NOT RUN, this host has no AArch64 assembler and no oracle"
fi
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b2: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

required="barrier cas excl rmw swp unaligned"
groups=$(grep '^case_' "$work/ours.txt" | awk '{print $1}' | cut -d_ -f2 | sort -u | tr '\n' ' ')
missing=""
for g in $required; do
  case " $groups " in *" $g "*) ;; *) missing="$missing $g" ;; esac
done
echo "arm64 b2: $(grep -c '^case_' "$work/ours.txt") cases, groups covered: $groups($(echo $groups | wc -w) of $(echo $required | wc -w))"
if [ -n "$missing" ]; then
  echo "arm64 b2: no case covers:$missing"
  exit 1
fi

if ! accounting=$(fixture_case_accounting fixtures/arm64/b2/cases.s "$work/oracle.txt" "$work/ours.txt"); then
  echo "arm64 b2: $accounting"
  exit 1
fi
printf '%s\n' "$accounting" | sed 's/^/arm64 b2: /'
if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b2: assertions - interpreter against the committed golden: RAN and agreed, every register and the flags"
else
  echo "arm64 b2: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
