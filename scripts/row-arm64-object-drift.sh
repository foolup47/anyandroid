#!/usr/bin/env bash
# The drift figure, as a row (docs/DECISIONS.md entry 680).
#
# scripts/arm64-object-drift.py compares the table against the census of the Luanti object's words. It was not a gate row:
# entry-figures.py ran it, so the drift numbers in an entry came from a subprocess inside the checker rather than from a line
# in the log, and a checker that measures its own inputs can certify a number that is older than the tree.
#
# The census is not in the tree - it is the object's word census, and no CI host carries the object - so on a host without it
# this row says so by name and the drift keys stay uncompared, which is the honest state on CI rather than a red for a file
# nobody committed.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
census=${LUANTI_CENSUS:-}
if [ -z "$census" ] || [ ! -f "$census" ]; then
  echo "arm64 object drift: skipped: no census at ${census:-<unset>}, so nothing was measured; set LUANTI_CENSUS to the object's word census"
  exit 0
fi
exec python3 scripts/arm64-object-drift.py --census "$census"
