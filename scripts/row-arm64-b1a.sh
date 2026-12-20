#!/usr/bin/env bash
# Rung B1, bundle B1a: the integer data-processing and branch groups, compared case by case against the
# oracle (docs/PLAN-M6.md section 4, docs/DECISIONS.md entries 164 and 165).
#
# The fixture is one blob of AArch64 code, assembled once. The oracle is Unicorn, which is QEMU's CPU core as a
# library, and the interpreter in crates/arm64 runs the same blob at the same addresses, so the two sides differ
# only in who executes the instructions. A case that traps in the interpreter fails the row even when the oracle
# would have produced the same registers, because a trap means the group is not covered.
#
# Coverage is a list of groups and not a case count: a case is named `case_<group>_<what>`, the row collects the
# group of every case it ran, prints them with an `(n of m)`, and fails when a group in the list has no case.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-591). The
# helper carries the three steps so every rung's row does them the same way: the pins are verified, the committed bytes are
# staged for the interpreter, and where an assembler exists the provenance assertions run. Nothing is printed as having run
# before it has.
# This host keeps its LLVM in $HOME/llvm; CI installs clang and LLVM on the path instead.
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b1a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b1a/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b1a: $pins_line"
  exit 1
fi
echo "arm64 b1a: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_CC_ARGS=()
  FIXTURE_ORACLE_ARGS=()
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b1a/cases.s); then
    echo "arm64 b1a: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b1a: /'
else
  echo "arm64 b1a: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b1a: live oracle against the committed golden: NOT RUN, this host has no AArch64 assembler and no oracle"
fi
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b1a: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

required="bitfield branch dp1src dpimm dpreg fp fp32 ldstimm ldstlit ldstpair ldstreg simd smc"
groups=$(grep '^case_' "$work/ours.txt" | awk '{print $1}' | cut -d_ -f2 | sort -u | tr '\n' ' ')
missing=""
for g in $required; do
  case " $groups " in *" $g "*) ;; *) missing="$missing $g" ;; esac
done
echo "arm64 b1a: $(grep -c '^case_' "$work/ours.txt") cases, groups covered: $groups($(echo $groups | wc -w) of $(echo $required | wc -w))"
if [ -n "$missing" ]; then
  echo "arm64 b1a: no case covers:$missing"
  exit 1
fi

# Each case declares the columns it writes, and only those are compared, so a column a case does not write is not compared at
# all rather than compared as whatever the runner left there (docs/DECISIONS.md entry 248). The declaration is applied and
# asserted inside fixture_case_accounting, once: running it twice on already-masked files fails, which this row did on the
# first cut of entry 593.

# The sentence that used to stand here was a fixed string that claimed more than the run did; the counters line
# printed by case-columns.py above is the row's statement now (docs/DECISIONS.md entry 251).
if ! accounting=$(fixture_case_accounting fixtures/arm64/b1a/cases.s "$work/oracle.txt" "$work/ours.txt"); then
  echo "arm64 b1a: $accounting"
  exit 1
fi
printf '%s\n' "$accounting" | sed 's/^/arm64 b1a: /'
if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b1a: assertions - interpreter against the committed golden: RAN and agreed, every case"
else
  echo "arm64 b1a: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
