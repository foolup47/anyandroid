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

# Which host this is, and whether this row's subject exists on it. A row that only has a subject on one host has to say so and
# skip on the other, because a row that fails where it was never written to run teaches a reader to discount the failure count
# (docs/DECISIONS.md entry 884).
host=$(uname -s 2>/dev/null || echo unknown)
echo "fault symbolize: this host is $host"

# Cargo names an example after the host: `pair` here, `pair.exe` on Windows. The first Windows run of this row asked llvm-nm
# about `target/debug/examples/pair` and was told it named no text symbol, which is what a path that does not exist looks like
# from nm's side - the row reported the tool's answer rather than its own missing subject (docs/DECISIONS.md entry 884).
image=""
for candidate in target/debug/examples/pair target/debug/examples/pair.exe; do
  if [ -f "$candidate" ]; then
    image=$candidate
    break
  fi
done
if [ -z "$image" ]; then
  # A row that needs an image builds it rather than waiting to be given one. The first Windows run of this row reported
  # "is present and llvm-nm named no text symbol in it" while the stderr it captured said "no such file or directory", so
  # the row asserted presence over evidence of absence and the symbolizer's Windows coverage was never measured
  # (docs/DECISIONS.md entry 892).
  cargo build -q -p anyandroid-arm64 --example pair > "$scratch/build.log" 2>&1 || true
  for candidate in target/debug/examples/pair target/debug/examples/pair.exe; do
    if [ -f "$candidate" ]; then
      image=$candidate
      break
    fi
  done
fi
if [ -z "$image" ]; then
  echo "fault symbolize: skipped, no example image is built on this host and building one did not produce it (looked for target/debug/examples/pair and pair.exe); the build said: $(head -2 "$scratch/build.log" 2>/dev/null | tr '\n' ' ')"
  exit 0
fi
echo "fault symbolize: the image is $image"
symbol=$("$nm" --defined-only "$image" 2>"$scratch/nm.err" | grep -E ' [Tt] ' | head -1)
if [ -z "$symbol" ]; then
  if grep -qi 'no such file' "$scratch/nm.err" 2>/dev/null; then
    # The file passed the test above and the tool cannot open it: that is this host's limit, and the row says so instead
    # of reporting the tool's answer as if it were the image's content (docs/DECISIONS.md entry 892).
    echo "fault symbolize: skipped, $image exists and $nm could not open it on this host: $(head -1 "$scratch/nm.err")"
    exit 0
  fi
  echo "fault symbolize: FAILED: $image is present and $nm named no text symbol in it, so the image was read and had nothing to look up: $(head -2 "$scratch/nm.err" | tr '\n' ' ')"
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
