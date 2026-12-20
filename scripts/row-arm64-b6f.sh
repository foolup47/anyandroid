#!/usr/bin/env bash
# Rung B6, sixth slice: a compiled variadic call, and the regression for the defect it found
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 184).
#
# Part one is the ABI check: a compiled function calls sumv(10, seed+1 .. seed+10). Eight arguments travel in
# x0..x7 and two on the stack, and the callee spills the register arguments into its register save area, so both
# halves of the calling convention have to be right for the sum to come out. The expected sum is 10*seed+55,
# written out in this row as arithmetic on the seed rather than taken from either runner.
#
# Part two is the regression for what part one found: `cmp x0, #1` is a SUBS whose destination is register 31,
# and with S set that is the zero register, not the stack pointer. The interpreter wrote the subtraction's
# result into sp, so the register save area landed at 0x30.. and zeroed the code the run was about to fetch. The
# regression keeps sp in a general register, runs the flags forms, and returns the difference, which must be 0.
#
# Both fixtures are compiled or assembled here and their code relocations applied by scripts/arm64-reloc.py: an
# unapplied `bl` is a branch to itself, which is a loop rather than an answer.
#
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 611). The two fixtures here are independent rather than two halves of one: the variadic one is compiled and carries the
# compiler identity its bytes came from, the stack-pointer one is assembled from hand-written .s and is compared on every host,
# and each has its own golden accumulated over its own three seeds.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6f
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b6f/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b6f: $pins_line"
  exit 1
fi
echo "arm64 b6f: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_CC_ARGS=(-O2 -ffreestanding -fno-pic)
  FIXTURE_OBJ_SCRIPT=scripts/arm64-reloc.py
  FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6f-varargs.py
  FIXTURE_ORACLE_RUNS=(7 11 100)
  FIXTURE_SECOND_INDEPENDENT=1
  FIXTURE_SECOND_NOUN=fixture
  FIXTURE_SECOND_SOURCE=fixtures/arm64/b6f/cmp_sp.s
  FIXTURE_SECOND_HAS_OWN_FLAGS=1
  FIXTURE_SECOND_CC_ARGS=()
  FIXTURE_SECOND_ORACLE_RUNS=(0 1 7)
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b6f/varargs.c); then
    echo "arm64 b6f: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b6f: /'
  if [ -s "$work/extract.txt" ]; then
    calls=$(grep -c 'kind 0x11b' "$work/extract.txt" || true)
    echo "arm64 b6f: the variadic fixture needed $calls call relocated, $(wc -c < "$work/cases.text") bytes of code"
    if [ "$calls" -lt 1 ]; then
      echo "arm64 b6f: the variadic fixture has no call to relocate, so it does not call sumv"
      exit 1
    fi
  else
    echo "arm64 b6f: the variadic fixture's call: NOT RUN, it is a relocation in an object this host's compiler did not produce"
  fi
else
  echo "arm64 b6f: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 compiler"
  echo "arm64 b6f: the second fixture's .text against the committed bytes: NOT RUN, this host has no AArch64 compiler"
  echo "arm64 b6f: live oracle against the committed golden: NOT RUN, this host has no AArch64 compiler and no oracle"
  echo "arm64 b6f: the second fixture's live oracle against the committed golden: NOT RUN, this host has no AArch64 compiler and no oracle"
fi

# The interpreter's output is written fresh each run: each golden beside the bytes is three lines, so a file left over from an
# earlier run would be compared against it and the row would fail for the wrong reason.
: > "$work/ours.txt"
: > "$work/ours2.txt"
status=0
for seed in 7 11 100; do
  cargo run -q -p anyandroid-arm64 --example aapcs -- "$work/cases.text" 0x0 "$work/syms.txt" "$seed" >> "$work/ours.txt"
  want=$(printf '%016x' $((10 * seed + 55)))
  line=$(grep "^probe seed $seed " "$work/ours.txt" || true)
  case "$line" in
    *"ret $want"*) echo "arm64 b6f: ten variadic arguments summed to $want, which is ten times the seed plus 55" ;;
    *) echo "arm64 b6f: seed $seed summed to something other than $want: $line"; status=1 ;;
  esac
done
for seed in 0 1 7; do
  cargo run -q -p anyandroid-arm64 --example aapcs -- "$work/cases2.text" 0x0 "$work/syms2.txt" "$seed" >> "$work/ours2.txt"
  line=$(grep "^probe seed $seed " "$work/ours2.txt" || true)
  case "$line" in
    *"ret 0000000000000000"*) echo "arm64 b6f: with seed $seed the stack pointer came back unchanged after cmp and cmn" ;;
    *) echo "arm64 b6f: seed $seed changed the stack pointer: $line"; status=1 ;;
  esac
done
if [ "$status" -ne 0 ]; then
  exit 1
fi

if grep -q TRAP "$work/ours.txt" "$work/ours2.txt"; then
  echo "arm64 b6f: the interpreter trapped:"
  grep TRAP "$work/ours.txt" "$work/ours2.txt"
  exit 1
fi
if [ ! -s "$work/ours.txt" ] || [ ! -s "$work/ours2.txt" ]; then
  echo "arm64 b6f: the interpreter produced no result lines for one of the two fixtures, so it was never compared"
  exit 1
fi

for pair in "varargs ours oracle" "cmp ours2 oracle2"; do
  set -- $pair
  if diff -u "$work/$3.txt" "$work/$2.txt" > "$work/$1.diff.txt"; then
    echo "arm64 b6f: assertions - $1: interpreter against the committed golden: RAN and agreed, every seed's return value"
  else
    echo "arm64 b6f: assertions - $1: interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
    head -20 "$work/$1.diff.txt"
    exit 1
  fi
done
