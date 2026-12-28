#!/bin/bash
# The placement decides which file is the image by testing `.exe` first, and that order is invisible on a host where the
# bare name does not exist: the case only bites when both names are on disk, which is what an MSYS host reports for a file
# it has as `foo.exe`. A self-test that passed under either order would leave the order untested (docs/DECISIONS.md entry
# 846), so this row asserts the case that only the order can pass and prints the script's own line.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

out=$(bash scripts/place-example-map.sh --self-test 2>&1) || {
  echo "map order: FAILED: the placement's own cases did not pass, and its own words are:" >&2
  printf '%s\n' "$out" | sed 's/^/map order:   /' >&2
  exit 1
}
printf '%s\n' "$out" | sed 's/^/map order: /'
if ! grep -q 'an image named without .exe is decided by the file that exists' <<<"$out"; then
  echo "map order: FAILED: the self-test passed without the case that decides an image from the file that exists, so the order this row is for is untested" >&2
  exit 1
fi
# The case is named in the self-test's own sentence, so a self-test that stopped running it cannot pass this row by
# printing the rest of the line: the clause is the last one and it is only printed when that case ran and passed.
echo "map order: the self-test decides an image named without .exe by the file that exists, which is the case the order is for"
