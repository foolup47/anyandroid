#!/usr/bin/env bash
# Rung B6, seventh slice: a call that crosses a thunk (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 185).
#
# `probe` calls an address that is not guest code. The harness services that call the way a host boundary would:
# it keeps the guest's return address, calls back into guest code with an argument of its own, waits for that
# nested call to come back, and lets the guest continue after its call. So one call crosses the boundary twice,
# and the answer travels back through both.
#
# The expected result is written out here as arithmetic on the seed: the boundary answers with 100, the guest
# callee adds one, and `probe` adds the seed it kept in a callee-saved register, so the return value is
# seed + 101. A resume at the wrong address, or a nested call that never came back, changes the value or never
# reaches the stop point.
#
# What this does not do: no host code runs. The boundary is an address the harness watches for, and the "host"
# side is this program's own bookkeeping. It is the shape of a thunk, not a real one.
#
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 607). The golden is the oracle's output for three seeds in order, named here rather than living only on a command line
# nothing re-runs, and the bytes are the text scripts/arm64-reloc.py produces from the assembled object.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6g
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b6g/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b6g: $pins_line"
  exit 1
fi
echo "arm64 b6g: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_OBJ_SCRIPT=scripts/arm64-reloc.py
  FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6g-thunk.py
  FIXTURE_ORACLE_RUNS=(0 7 100)
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b6g/thunk.s); then
    echo "arm64 b6g: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b6g: /'
  echo "arm64 b6g: $(wc -c < "$work/cases.text") bytes of code"
else
  echo "arm64 b6g: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b6g: live oracle against the committed golden: NOT RUN, this host has no AArch64 assembler and no oracle"
fi

# The interpreter's output is written fresh each run: the golden beside the bytes is three lines, so a file left over
# from an earlier run would be compared against it and the row would fail for the wrong reason.
: > "$work/ours.txt"
status=0
for seed in 0 7 100; do
  cargo run -q -p anyandroid-arm64 --example thunk -- "$work/cases.text" 0x0 "$work/syms.txt" "$seed" >> "$work/ours.txt"
  want=$(printf '%016x' $((seed + 101)))
  line=$(grep "^probe seed $seed " "$work/ours.txt" || true)
  case "$line" in
    *"crossed 1 ret $want"*) echo "arm64 b6g: seed $seed crossed the boundary once and returned $want, which is the seed plus 101" ;;
    *) echo "arm64 b6g: seed $seed did not return $want across one crossing: $line"; status=1 ;;
  esac
done
if [ "$status" -ne 0 ]; then
  exit 1
fi

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6g: the interpreter trapped:"
  grep TRAP "$work/ours.txt"
  exit 1
fi
if [ ! -s "$work/ours.txt" ]; then
  echo "arm64 b6g: the interpreter produced no result lines, so no seed was compared"
  exit 1
fi

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6g: assertions - interpreter against the committed golden: RAN and agreed, every seed's return value and crossing count"
else
  echo "arm64 b6g: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
