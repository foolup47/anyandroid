#!/bin/bash
# Does the fixture keep measuring the translator on a host whose compiler is not the one that made its bytes?
#
# The design is right and was never asserted (docs/DECISIONS.md entry 897). A compiled fixture carries the identity of the
# compiler that produced it, because two clang versions do not emit the same code for the same source, so the rebuild leg
# cannot run everywhere. The pins leg and the oracle leg can, and they are the ones that measure this tree: the pins check says
# the committed bytes, the golden and the source's digest are the files they claim to be, and the oracle runs over the
# committed bytes and compares its result with the golden.
#
# One case per leg, deliberately (docs/DECISIONS.md entry 898). The first version drove the whole provenance function and redded
# on legs it did not control - a pins sentence that function never prints for this fixture, bytes staged one directory up from
# the path the oracle opens - so each case here runs one thing and asserts that thing's own output.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
. scripts/arm64-fixture.sh

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fresh() {  # <recorded identity> - a copy of b6b's prebuilt directory, re-pinned for the identity it is given
  rm -rf "$work/prebuilt" "$work/out"
  cp -a fixtures/arm64/b6b/prebuilt "$work/prebuilt"
  mkdir -p "$work/out"
  printf '%s\n' "$1" > "$work/prebuilt/compiler.txt"
  local sha
  sha=$(sha256sum "$work/prebuilt/compiler.txt" | cut -d' ' -f1)
  sed -i "s|^[0-9a-f]\{64\}  compiler.txt$|$sha  compiler.txt|" "$work/prebuilt/pins.txt"
}

# 1. The pins leg, and it can fail. The helper the real rows call prints which bytes the pins describe; a changed byte in the
# copy must be refused, or the leg is a line that always says yes.
fresh "clang version 0.0.0-not-a-host"
if ! pins=$(fixture_pins "$work/prebuilt"); then
  echo "fixture provenance split: the pins leg refused a copy whose pins it was given: $pins"; exit 1
fi
grep -qE '^[0-9]+ file\(s\) match their pins, [0-9a-f]{64} for the text$' <<<"$pins" \
  || { echo "fixture provenance split: the pins leg printed something other than its own shape: $pins"; exit 1; }
echo "fixture provenance split: the pins leg runs: $pins"
printf 'x' >> "$work/prebuilt/cases.text"
if pins=$(fixture_pins "$work/prebuilt" 2>&1); then
  echo "fixture provenance split: the pins leg accepted a copy with a changed byte, so it is not a check: $pins"; exit 1
fi
grep -q 'FAILED: the committed fixture does not match its pins' <<<"$pins" \
  || { echo "fixture provenance split: a changed byte was refused for the wrong reason: $pins"; exit 1; }
echo "fixture provenance split: a changed byte in the committed bytes is refused by the pins leg"

# The remaining cases need a compiler to ask its version, and one of them needs it to compile.
cc=""
for candidate in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$candidate" >/dev/null 2>&1 && "$candidate" --version >/dev/null 2>&1; then cc=$candidate; break; fi
done
if [ -z "$cc" ]; then
  echo "fixture provenance split: skipped, the rebuild cases need an AArch64-capable clang and this host has none; the pins leg above ran"
  exit 0
fi
host_id=$("$cc" --version 2>/dev/null | sed -n 's/.*\(clang version [^ ]*\).*/\1/p' | head -1)
host_id=${host_id:-a compiler whose version could not be read}
FIXTURE_CC_ARGS=(-O2 -ffreestanding -fno-pic -ftls-model=local-exec)
FIXTURE_OBJ_SCRIPT=scripts/arm64-tprel.py
FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6b-tls.py
FIXTURE_ORACLE_RUNS=(2)

# 2. The rebuild leg against a recorded identity no host has: it names both identities and stays closed, and the oracle leg
# still runs over the committed bytes and agrees.
fresh "clang version 0.0.0-not-a-host"
fixture_stage "$work/prebuilt" "$work/out" >/dev/null
out=$(fixture_provenance "$work/prebuilt" "$work/out" "$cc" fixtures/arm64/b6b/tls.c 2>&1) || true
grep -q "the committed bytes came from \"clang version 0.0.0-not-a-host\" and this host's compiler is \"$host_id\"" <<<"$out" \
  || { echo "fixture provenance split: the rebuild leg did not name both identities: $out"; exit 1; }
grep -q 'assembled .text against the committed bytes: RAN' <<<"$out" \
  && { echo "fixture provenance split: the rebuild leg ran against a compiler it was not built with: $out"; exit 1; }
# The oracle leg asks for what the tree promises on the host the row is running on. On Linux that is a run that agrees, and
# that assertion stays exactly as strong as it was. On a host where the live oracle does not run, the fixture says so in its own
# output and cites why (docs/DECISIONS.md entry 639), and this case names the part it could not measure rather than reading that
# refusal as a pass: the case still fails if the line is missing or if the citation is not the one the tree gives.
if grep -q 'live oracle against the committed golden: RAN and equal' <<<"$out"; then
  oracle="the oracle leg runs over the committed bytes and agrees"
else
  grep -q 'live oracle against the committed golden: NOT RUN, this row runs its live oracle on Linux only.*docs/DECISIONS.md entry 639' <<<"$out" \
    || { echo "fixture provenance split: the oracle leg neither ran over the committed bytes nor named entry 639 as the reason it does not run here: $out"; exit 1; }
  oracle="the oracle leg does not run on this host (docs/DECISIONS.md entry 639: the live oracle runs on Linux only), so this case measured the rebuild leg's two identities and could not measure the oracle"
fi
echo "fixture provenance split: with a recorded identity no host has, the rebuild leg names both identities and stays closed, and $oracle"

# 3. The rebuild leg against this host's own identity: it runs. It is not asked to agree, because the committed bytes came from
# the recorded compiler and a different one does not emit them again; asking for equality here would make the case a test of
# whether the host owns the recorded clang, which is what the gate exists to survive rather than to require.
fresh "$host_id"
fixture_stage "$work/prebuilt" "$work/out" >/dev/null
out2=$(fixture_provenance "$work/prebuilt" "$work/out" "$cc" fixtures/arm64/b6b/tls.c 2>&1) || true
if grep -q 'assembled .text against the committed bytes: NOT RUN' <<<"$out2"; then
  echo "fixture provenance split: the rebuild leg stayed closed when the recorded identity was this host's: $out2"; exit 1
fi
echo "fixture provenance split: with this host's own identity recorded, the rebuild leg runs rather than naming both identities"
