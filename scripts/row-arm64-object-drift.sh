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
object=${LUANTI_OBJECT:-/tmp/libluanti-arm64.so}
if [ ! -f "$object" ]; then
  echo "arm64 object drift: skipped: no object at $object, so nothing was measured; set LUANTI_OBJECT to the object's path"
  exit 0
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
