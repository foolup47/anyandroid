#!/usr/bin/env bash
# B3 groundwork: a compiled fixture whose nested frames survive compilation, checked in the object that is built
# (docs/DECISIONS.md entry 203).
#
# Why this row exists: the census object in fixtures/arm64/b3 is built at -O2, and at -O2 its `inner` and `middle`
# are inlined into the function that catches, so that object does not carry the three frames its source writes. A
# fixture for the B3 acceptance sentence has to be checked in the object, not in the source, and this row is that
# check: three external functions, each noinline, each reached by a call from the one before.
#
# The FDE census is part of the row since entry 204: scripts/arm64-ehframe.py applies the eight-byte pc-relative
# reference a compiler emits for the personality routine and for the language-specific table, and the three FDEs are
# then matched against the three function symbols, which is the same check entries 190 and 200 make on their own
# tables.
#
# The negative control is part of the row: the same source with the noinline attributes removed must be refused by
# name, or the positive case proves nothing.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b3frames" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b3frames
mkdir -p "$work"

cc=""
for c in clang++ clang++-14 clang++-15 clang++-16 clang++-17 clang; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b3frames: no clang to compile the fixture with"
  exit 1
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c -O2 fixtures/arm64/b3frames/frames.cpp -o "$work/frames.o"
echo "arm64 b3frames: fixture compiled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
echo "arm64 b3frames: object sha256 $(sha256sum "$work/frames.o" | cut -d' ' -f1)"
python3 scripts/arm64-frames.py "$work/frames.o" --funcs "$work/funcs.txt" frames_outer frames_middle frames_inner | tee "$work/frames.txt"
echo "arm64 b3frames: three frames in the object, each with its own extent and its own call site"
python3 scripts/arm64-ehframe.py "$work/frames.o" "$work/eh_frame.bin" "$work/syms.txt" | tail -1
python3 scripts/arm64-cfi.py --census "$work/eh_frame.bin" 0x0 | tail -3
match=$(python3 scripts/arm64-cfi.py --match-symbols "$work/eh_frame.bin" "$work/funcs.txt" 0x0)
echo "arm64 b3frames: $match"
case "$match" in
  "fdes matching a function symbol's start and size: 3 of 3") ;;
  *) echo "arm64 b3frames: the object's .eh_frame does not carry one FDE per function"; exit 1 ;;
esac

# The negative control: the same source without the noinline attributes. The calls are gone and the row's own check
# has to say so.
sed 's/__attribute__((noinline)) //g' fixtures/arm64/b3frames/frames.cpp > "$work/inlined.cpp"
"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c -O2 "$work/inlined.cpp" -o "$work/inlined.o"
if python3 scripts/arm64-frames.py "$work/inlined.o" frames_outer frames_middle frames_inner > "$work/inlined.txt" 2>&1; then
  echo "arm64 b3frames: the same source without noinline passed the frame check, so the check cannot fail"
  cat "$work/inlined.txt"
  exit 1
fi
echo "arm64 b3frames: the same source without noinline is refused, so the frame check can fail: $(head -1 "$work/inlined.txt")"
