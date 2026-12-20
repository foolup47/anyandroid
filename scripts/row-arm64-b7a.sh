#!/usr/bin/env bash
# Rung B7, first slice: walking a frame chain and recovering each frame's return address and stack pointer
# (docs/DECISIONS.md entry 189).
#
# Five nested frames, each with the standard AArch64 frame record: the caller's frame pointer and the return
# address, saved as a pair at the top of the frame, with x29 pointing at it. The innermost frame stores its own
# frame pointer and returns normally, so the walk starts from a value the guest produced. The walk itself is the
# frame-pointer one: return address at [fp+8], stack pointer the frame was entered with at fp+16, previous frame
# pointer at [fp].
#
# The expected values are computed here from the fixture's own symbols, not read from the run: every function in
# the fixture is stp, mov, bl, ldp, ret, so a return address is that function's start plus 0xc, and the frames are
# sixteen bytes apart, so the stack pointers descend from the initial one by sixteen each.
#
# This is not exception handling. No CFI is read, nothing is unwound in the sense a C++ throw unwinds, and no
# personality routine or landing pad is involved: it is the frame chain, which is what a debugger or a profiler
# walks first.
#
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 612). This rung has no oracle: its expected values are computed from the fixture's own symbols by this row, so the fixture
# carries bytes and symbols and no golden, and the helper names the oracle half as not applicable rather than as skipped.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b7a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b7a/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b7a: $pins_line"
  exit 1
fi
echo "arm64 b7a: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_OBJ_SCRIPT=scripts/arm64-reloc.py
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b7a/frames.s); then
    echo "arm64 b7a: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b7a: /'
else
  echo "arm64 b7a: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b7a: live oracle against the committed golden: NOT RUN, this fixture has no golden because no oracle runs it"
fi

cargo build -q -p anyandroid-arm64 --example frames
./target/debug/examples/frames "$work/cases.text" 0x0 "$work/syms.txt" | tee "$work/ours.txt"
if [ ! -s "$work/ours.txt" ]; then
  echo "arm64 b7a: the interpreter produced no result lines, so no frame was compared"
  exit 1
fi

sym() { awk -v n="$1" '$1==n{print $2}' "$work/syms.txt"; }
entry=$(sym entry); f0=$(sym f0); f1=$(sym f1); f2=$(sym f2); stop=$(sym stop_point)
status=0
check() {
  if grep -qx "$1" "$work/ours.txt"; then
    echo "arm64 b7a: $2"
  else
    echo "arm64 b7a: expected [$1]"
    status=1
  fi
}
# The fixture's functions are stp, mov, bl, ldp, ret: the return address is the instruction after the bl.
check "frame 0 pc $(printf '0x%x' $((0x$f2 + 0xc))) sp 0x2fc0" "the innermost frame returns into f2, sixteen bytes below f1's frame"
check "frame 1 pc $(printf '0x%x' $((0x$f1 + 0xc))) sp 0x2fd0" "the next frame returns into f1"
check "frame 2 pc $(printf '0x%x' $((0x$f0 + 0xc))) sp 0x2fe0" "the next returns into f0"
check "frame 3 pc $(printf '0x%x' $((0x$entry + 0xc))) sp 0x2ff0" "the next returns into entry"
check "frame 4 pc $(printf '0x%x' $((0x$stop))) sp 0x3000" "the outermost frame's return address is the stop address, and its stack pointer is the one the run started with"
check "frames 5 chain ends at 0x0" "the walk stopped at the zero frame pointer after five frames"
if [ "$status" -ne 0 ]; then
  exit 1
fi
echo "arm64 b7a: assertions - the interpreter's frame chain against the values computed from the committed symbols: RAN and agreed, five frames"
