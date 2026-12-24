#!/usr/bin/env bash
# The drift figure, as a row, with the census generated from the object in this run (docs/DECISIONS.md entries 680 and 684).
#
# Why it is not a pinned file any more: the census used to be a file somebody generated once and left in /tmp, and it
# counted `.text` and nothing else. This object's `.plt` is 34,400 executable words that the loader maps, and they carry
# every sub-immediate the object has (695 of them) and 10,316 of its add-immediates - so the coverage figure was a figure
# about a file rather than about the object, and the instruction the table refused was invisible to the instrument that
# would have reported it. A pinned census is a figure about a file; this one is generated here, over every executable
# section, and the object's sha256 is printed with the numbers so a reader knows which bytes they describe.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# The object is fetched by the row that needs it, the way the a5 rows fetch theirs, rather than defaulted to a /tmp path
# that exists on one host and nowhere in a workflow: that default is how this row skipped on every CI run while the entry
# said the figure was measured there (docs/DECISIONS.md entries 684 and 686). LUANTI_OBJECT still overrides, for a caller
# measuring a different object, and the sha256 of whatever it read is in the row's line.
if [ -n "${LUANTI_OBJECT:-}" ]; then
  object=$LUANTI_OBJECT
  if [ ! -f "$object" ]; then
    if [ -f target/fetch-failed ]; then
      echo "arm64 object drift: skipped unexpectedly: a fetch of the pinned object was attempted on this host and failed, so its absence is a failure rather than a host fact. The fetch said: $(head -1 target/fetch-failed)"
      exit 0
    fi
    echo "arm64 object drift: skipped: LUANTI_OBJECT names $object and it is not there, so nothing was measured"
    exit 0
  fi
else
  # The fetch's exit status decides between an environment and a defect: 3 is "the bytes never came" and skips, 1 is "the
  # bytes came and are not the pinned object" and reds. The first version turned both into a skip, so a changed pin read as
  # a runner without a network and only the gate's skipped count told them apart (docs/DECISIONS.md entry 688).
  fetch_rc=0
  object=$(bash scripts/arm64-object.sh) || fetch_rc=$?
  case "$fetch_rc" in
    0) ;;
    3) echo "arm64 object drift: skipped unexpectedly: the object could not be fetched, so a fetch was attempted here and failed; the fetch's own reason is above"
       exit 0 ;;
    *) echo "arm64 object drift: FAILED: the object fetch exited $fetch_rc, which is not an environment (3) - bytes came back that are not the pinned object, so the pinned input changed under us; the fetch's own reason is above"
       exit 1 ;;
  esac
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sha=$(sha256sum "$object" | cut -d' ' -f1)
python3 scripts/arm64-object-words.py "$object" > "$work/words.txt" 2> "$work/words.err"
scope=$(sed -n 's/^arm64 object words: .*over the executable sections \(.*\), [0-9]* word(s) in all$/\1/p' "$work/words.err")
if [ -z "$scope" ]; then
  echo "arm64 object drift: FAILED: the word extractor did not say which sections it counted"
  cat "$work/words.err"
  exit 1
fi
cargo run -q -p anyandroid-arm64 --example translator_census -- "$work/words.txt" > "$work/census.txt" 2> "$work/census.err" || {
  echo "arm64 object drift: FAILED: the translator census did not run"
  tail -3 "$work/census.err"
  exit 1
}
python3 scripts/arm64-object-drift.py --census "$work/census.txt"
echo "arm64 object drift: the census was generated in this run from $object sha256 $sha over the executable sections $scope"
