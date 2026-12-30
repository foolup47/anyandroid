#!/bin/bash
# The symbolizer resolves a record's module offsets into functions, and says `unresolved` rather than dropping a frame.
#
# What it measures on this host: that a frame written as `[in <module> + 0x<offset>]` comes back as the function the offset
# falls in, against a linked image this tree built, and that an offset with no symbol at or below it is reported rather than
# skipped. What it does not measure here: the runner's own modules, which exist only on the host that faulted - the row that
# resolves those runs in the job that crashed, on the artifacts that build left behind (docs/DECISIONS.md entry 881).
set -Eu
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
export LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-$HOME/llvm/usr/lib/x86_64-linux-gnu}"
nm=$(command -v llvm-nm-14 || command -v llvm-nm || echo "$HOME/llvm/usr/bin/llvm-nm-14")
failures=0
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

image=target/debug/examples/pair
if [ ! -f "$image" ]; then
  echo "fault symbolize: $image is not built, so this row has no image to resolve against"
  exit 1
fi
symbol=$("$nm" --defined-only "$image" 2>/dev/null | grep -E ' [Tt] ' | head -1)
if [ -z "$symbol" ]; then
  echo "fault symbolize: $nm named no text symbol in $image, so there is nothing to look up"
  exit 1
fi
addr=$(printf '%s' "$symbol" | awk '{print $1}')
name=$(printf '%s' "$symbol" | awk '{print $3}')
printf 'loader fault: the words above it that name code are: 0x1 [in pair + 0x%s], 0x2 [in pair + 0x1]; line 1 of at most 24, continued to the next handler\n' "$addr" > "$scratch/record.txt"
out=$(python3 scripts/fault-symbolize.py "$scratch/record.txt" "pair=$image")
if ! grep -q "pair + 0x$addr: " <<< "$out"; then
  echo "fault symbolize: FAILED: the frame at 0x$addr was not resolved, and the output was: $out" >&2
  failures=$((failures + 1))
fi
if ! grep -q "pair + 0x1: unresolved" <<< "$out"; then
  echo "fault symbolize: FAILED: an offset with no symbol at or below it was not reported as unresolved: $out" >&2
  failures=$((failures + 1))
fi
if ! grep -q "symbolize: 1 resolved, 1 unresolved" <<< "$out"; then
  echo "fault symbolize: FAILED: the counts do not read 1 and 1: $out" >&2
  failures=$((failures + 1))
fi
if [ "$failures" -ne 0 ]; then
  echo "fault symbolize: $failures failure(s)"
  exit 1
fi
echo "fault symbolize: a frame's module offset resolves to the function it falls in, an offset with no symbol at or below it is reported as unresolved rather than dropped, and the counts state both"
