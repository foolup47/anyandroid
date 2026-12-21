#!/usr/bin/env bash
# The guard fixture has a regeneration path: its source assembles to the committed bytes, the live oracle reproduces the
# committed golden, and FIXTURE_WRITE=1 rewrites both from this run (docs/DECISIONS.md entry 689).
#
# Why a row of its own: the guard fixture was committed as bytes with a pins.txt and nothing that could rebuild it, so a
# case could not be added to it without a hand and an assembler that nobody could repeat - which is why the below-base case
# was written and reverted twice before this row existed. The bytes are checked against their source here, the source's own
# digest is pinned beside them so a source that grew without a rebuild reds on every host, and the golden is the live
# oracle's output rather than a file somebody left in place.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
# This host keeps its LLVM in $HOME/llvm; CI installs clang and LLVM on the path instead.
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-guard
mkdir -p "$work"
# The assembler search is a list and a candidate counts only if it runs, the way the sweep row's is: asking `command -v
# clang` alone printed NOT RUN on a host that had one, and an empty `$cc` here ran the empty command, which the verifier
# saw as "line 86: : command not found" followed by a FileNotFoundError - a red that says four wrong things about a host
# with no compiler (docs/DECISIONS.md entries 687 and 690).
cc=""
cc_ld=""
searched=()
for cand in "clang|" "$HOME/llvm/usr/bin/clang|$HOME/llvm/usr/lib/x86_64-linux-gnu" "clang-14|" "clang-15|" "clang-16|" "clang-17|"; do
  bin=${cand%%|*}
  lib=${cand#*|}
  searched+=("$bin")
  [ -n "$cc" ] && continue
  case "$bin" in
    */*) [ -x "$bin" ] || continue ;;
    *) command -v "$bin" >/dev/null 2>&1 || continue ;;
  esac
  if [ -n "$lib" ] && ! LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$bin" --version >/dev/null 2>&1; then
    continue
  fi
  cc=$bin
  cc_ld=$lib
done
[ -n "$cc" ] && [ -n "$cc_ld" ] && export LD_LIBRARY_PATH="$cc_ld${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
. scripts/arm64-fixture.sh
fixture=fixtures/arm64/guard/prebuilt
src=fixtures/arm64/guard/cases.s
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 guard: $pins_line"
  exit 1
fi
echo "arm64 guard: the committed fixture: $pins_line"
# The source's digest, beside the bytes it produces: the byte comparison below needs an assembler and is NOT RUN where
# there is none, and a digest needs nothing, so a source that grew without a rebuild is caught everywhere
# (docs/DECISIONS.md entries 687 and 689).
src_pin=$(sed -n 's/^\([0-9a-f]\{64\}\)  \.\.\/cases\.s$/\1/p' "$fixture/pins.txt")
src_now=$(sha256sum "$src" | cut -d' ' -f1)
if [ -z "$src_pin" ]; then
  echo "arm64 guard: FAILED: pins.txt carries no digest for cases.s, so a source that changed without its bytes being rebuilt reds nowhere"
  exit 1
elif [ "$src_pin" != "$src_now" ]; then
  echo "arm64 guard: FAILED: cases.s is $src_now and pins.txt pins $src_pin: the source changed and the committed bytes were not rebuilt from it"
  exit 1
fi
echo "arm64 guard: the source's digest is pinned beside the bytes and matches: $src_now"
fixture_stage "$fixture" "$work"
if [ -z "$cc" ]; then
  echo "arm64 guard: assembled .text against the committed bytes: NOT RUN, no AArch64 assembler among: $(printf '%s ' "${searched[@]}")"
  echo "arm64 guard: the pins and the source's digest were checked, and the bytes were not rebuilt or compared on this host"
  exit 0
fi
# Which compiler produced the committed bytes is printed, so a reader can see the identity the comparison was made under
# rather than inferring it from a runner's image (docs/DECISIONS.md entry 690).
echo "arm64 guard: assembler $cc ($("$cc" --version 2>/dev/null | head -1))${cc_ld:+, libraries in $cc_ld}"
if ! fixture_provenance "$fixture" "$work" "$cc" "$src"; then
  exit 1
fi
echo "arm64 guard: the committed bytes are this source's bytes, and the source's digest is pinned beside them"
