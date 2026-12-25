#!/usr/bin/env bash
# Copy a freshly built shim DLL to a path that outlives the run that built it, and print that path.
#
# Why this exists: `scripts/build-shim-dll.sh` links into a directory unique to its run and removes that directory on exit,
# because the fixed path under the shared target tree is one something else can hold and retrying there cannot help
# (docs/DECISIONS.md entry 754). The trap was right and the script's contract was a path printed on its last line, so a host
# that built the DLL successfully deleted it before any of the four consumers could open it, and each of them failed on "which
# is not a file" (docs/DECISIONS.md entry 758). The artefact is copied out here, before the trap runs, and this script is
# separate so the copy can be driven on a host that cannot build a PE image at all.
#
# The destination is the gate's own working area, not the shared cargo target tree, and `scripts/gate.sh` removes it once
# where a run begins rather than once per row: a copy left behind by a row that died must not be read by a later row that
# thinks it just built one, because that is a measurement of the wrong object rather than a missing file.
#
# usage: scripts/shim-publish.sh <built-dll> [destination]
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
built=${1:-}
dest=${2:-${SHIM_DLL_OUT:-target/shim/anyandroid_shim.dll}}
if [ -z "$built" ]; then
  echo "shim publish: FAILED: no built DLL was named, so there is nothing to publish" >&2
  exit 2
fi
if [ ! -f "$built" ]; then
  echo "shim publish: FAILED: $built is not a file, so the build produced nothing to publish" >&2
  exit 1
fi
# The copy is what the caller's next line opens, so a failure here is a failure of the build and never a skip: a skip would
# let a row that cannot open the DLL read as a host fact. The directory is made here and its failure takes the same sentence,
# because an unwritable destination and an unreadable source are the same finding to the caller.
# The copy's own words are kept and printed on failure. The first version sent them to stdout inside the if, the caller
# captured stdout into its path variable, and the failure printed this script's sentence and never the reason - a failure
# that hides its reason is the defect this tree has spent the night removing (docs/DECISIONS.md entry 761).
copy_why=""
if ! copy_why=$( { mkdir -p "$(dirname "$dest")" && cp "$built" "$dest"; } 2>&1 ); then
  echo "shim publish: the copy to $dest failed; its own words: $copy_why" >&2
  # One name in one directory that several rows write is a lock waiting for a bad day: a row killed while it held the file
  # leaves the name locked for the rest of the job, and every later row fails on a name it cannot open. So a failed copy is
  # retried once onto a name no other row can be holding (docs/DECISIONS.md entry 761).
  dest="${dest%.dll}-$$.dll"
  echo "shim publish: retrying onto a name this process alone can be holding: $dest" >&2
  if ! copy_why=$( { mkdir -p "$(dirname "$dest")" && cp "$built" "$dest"; } 2>&1 ); then
    echo "shim publish: FAILED: the built DLL at $built could not be copied to $dest either; its own words: $copy_why" >&2
    exit 1
  fi
  echo "shim publish: the second name worked, so the first was held rather than unwritable" >&2
fi
# The path is checked before it is printed. Something that is a directory on the destination name makes `cp` copy the DLL
# INTO it and exit 0, so the first version printed a directory as the published path with no bytes behind it, and the row
# that took it failed to open a DLL rather than the publish failing - the same class as the retry, and the other way a name
# cannot be used (docs/DECISIONS.md entry 762).
if [ ! -f "$dest" ] || [ ! -s "$dest" ]; then
  if [ -d "$dest" ]; then
    why="it is a directory, so the copy went inside it rather than onto the name"
  elif [ ! -e "$dest" ]; then
    why="nothing exists at that path after the copy"
  else
    why="it is not a regular file, or it has no bytes"
  fi
  echo "shim publish: FAILED: $dest is not a published DLL because $why" >&2
  exit 1
fi
# The symbol map the link writes beside the DLL is part of what this publish hands on, and it is copied under the name the
# consumers ask for: `<published DLL>.map`, so `target/shim/anyandroid_shim.dll.map`. The first Windows run that produced a map
# at all left it in the build directory, which the trap deletes, while the row that turns a fault offset into a function asked
# for the published name and printed the refusal naming it - two components, one file, no shared answer
# (docs/DECISIONS.md entry 782). The copy is stated either way: a host that built without a map is a fact the next row reads,
# not a failure of this publish, because the build is what asserts a requested map exists (docs/DECISIONS.md entry 781).
built_map="${built%.dll}.map"
if [ -f "$built_map" ]; then
  map_dest="$dest.map"
  if ! map_why=$( { cp "$built_map" "$map_dest"; } 2>&1 ); then
    echo "shim publish: FAILED: the map at $built_map could not be copied to $map_dest; its own words: $map_why" >&2
    exit 1
  fi
  echo "shim publish: the map beside the DLL, $built_map ($(wc -c < "$built_map" | tr -d ' ') bytes), was copied to $map_dest, which is the name the row that names a fault offset asks for" >&2
else
  echo "shim publish: there is no map beside $built, so no $dest.map was published and a row that needs one will say so rather than resolve an offset to nothing" >&2
fi
echo "shim publish: $built was copied to $dest ($(wc -c < "$dest" | tr -d ' ') bytes), which the trap that removes the build directory does not touch" >&2
echo "$dest"
