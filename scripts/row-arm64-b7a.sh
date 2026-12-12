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
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b7a" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b7a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b7a: no clang to assemble the fixture with"
  exit 1
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b7a/frames.s -o "$work/frames.o"
echo "arm64 b7a: fixture assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
python3 scripts/arm64-reloc.py "$work/frames.o" "$work/frames.text" "$work/syms.txt" | tail -1
cargo build -q -p anyandroid-arm64 --example frames
./target/debug/examples/frames "$work/frames.text" 0x0 "$work/syms.txt" | tee "$work/ours.txt"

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
