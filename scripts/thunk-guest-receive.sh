#!/bin/bash
# Take the guest the fixture job built, print the sha256 it recorded, and hand both to the gate that follows.
#
# Why it exists: the Windows job cannot build the guest, so it downloads the bytes and the number that describes them and
# passes both to the row, which fails when they disagree (docs/DECISIONS.md entry 461). It is a script rather than a
# multi-line `run:` block for the reason scripts/thunk-guest-artifact.sh gives.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=${1:-target/handed-over}
guest="$dir/thunk-guest.so"
recorded="$dir/thunk-guest.sha256"
if [ ! -f "$guest" ] || [ ! -f "$recorded" ]; then
  echo "thunk guest receive: the hand-off is not here - looked for $guest and $recorded" >&2
  exit 1
fi
sha=$(cat "$recorded")
echo "thunk guest receive: $guest, $(stat -c %s "$guest") bytes, sha256 recorded by the job that built it: $sha"
echo "thunk guest receive: here it is $(sha256sum "$guest" | cut -d' ' -f1)"
if [ -n "${GITHUB_ENV:-}" ]; then
  {
    echo "THUNK_RAISE_GUEST=$PWD/$guest"
    echo "THUNK_RAISE_GUEST_SHA256=$sha"
  } >> "$GITHUB_ENV"
  echo "thunk guest receive: handed to the gate through GITHUB_ENV"
else
  echo "thunk guest receive: no GITHUB_ENV here, so this run prints the hand-off and exports nothing"
fi
