#!/usr/bin/env bash
# What a job loaded from an artifact, by digest (docs/DECISIONS.md entry 136).
#   scripts/artifact-digest.sh DIR
#
# A job that reads an artifact another job wrote is reading a file it did not build, and when a run has more than
# one attempt the artifact's name alone no longer says which attempt wrote it. So every artifact this workflow
# passes between jobs carries the attempt in its name, and the job that reads one prints the digest of what it
# actually loaded: one line per file, then one digest over the sorted list, which is the number to compare with
# the writing job's copy.
set -euo pipefail
DIR=${1:?usage: artifact-digest.sh DIR}
if [ ! -d "$DIR" ]; then
  echo "artifact: $DIR does not exist, so this job loaded nothing" >&2
  exit 1
fi
files=$(find "$DIR" -type f | LC_ALL=C sort)
count=$(printf '%s\n' "$files" | grep -c . || true)
echo "artifact: $DIR: $count files"
if [ "$count" -eq 0 ]; then
  echo "artifact: $DIR is empty, and no artifact this tree uploads is empty" >&2
  exit 1
fi
printf '%s\n' "$files" | while IFS= read -r f; do
  echo "artifact:   $(sha256sum "$f" | cut -d' ' -f1)  $(basename "$f")"
done
digest=$(printf '%s\n' "$files" | while IFS= read -r f; do
  printf '%s  %s\n' "$(sha256sum "$f" | cut -d' ' -f1)" "$(basename "$f")"
done | sha256sum | cut -d' ' -f1)
echo "artifact: $DIR digest over the sorted file list: sha256 $digest"
