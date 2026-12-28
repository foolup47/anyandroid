#!/usr/bin/env bash
# Place an image's symbol map beside it, under the name the resolver reads.
#
# The harness link writes a map named after the example target, and on Windows the image carries `.exe`, so the map for
# `p0_control.exe` is written as `p0_control.map` while a linker that appends `.map` to the image name would write
# `p0_control.exe.map`. Both are this image's map, and the copy always lands at `<image>.map`, which is the name
# `scripts/fault-functions.py` reads when it turns a module path into its map (docs/DECISIONS.md entries 842 and 844).
#
# This script is the one place that rule lives. The instrument and each row that builds an image call it, so the placement
# happens where the image is built rather than inside one row's instrument, and no row has to know how the instrument
# works to have its own map placed (docs/DECISIONS.md entry 844).
#
# usage: place-example-map.sh <image> [<destination>|'-'] [<candidate>...]
#   With no candidates it searches `target` for the two names. With candidates it takes them as given, in order, which is
#   how `scripts/example-map-check.sh` passes the maps it already found.
set -uo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" = "--self-test" ]; then
  # Three cases, because Windows is the host where the name matters: an image without `.exe` takes a map named after it; an
  # image named `foo.exe` takes both `foo.map` and `foo.exe.map`; and neither takes a map named after another image.
  d=$(mktemp -d) || exit 1
  trap 'rm -rf "$d"' EXIT
  mkdir -p "$d/out" "$d/elsewhere"
  : >"$d/out/demo"
  : >"$d/out/foo.exe"
  printf 'demo map\n' >"$d/elsewhere/demo.map"
  printf 'foo map\n' >"$d/elsewhere/foo.map"
  printf 'foo exe map\n' >"$d/elsewhere/foo.exe.map"
  printf 'other map\n' >"$d/elsewhere/other.map"
  if ! bash "$0" "$d/out/demo" "$d/out/demo.map" "$d/elsewhere/demo.map" "$d/elsewhere/other.map" > /dev/null || ! grep -q 'demo map' "$d/out/demo.map"; then
    echo "place map: FAILED: the map named after the image was not placed beside it"; exit 1
  fi
  rm -f "$d/out/demo.map"
  if ! bash "$0" "$d/out/foo.exe" "$d/out/foo.exe.map" "$d/elsewhere/foo.map" "$d/elsewhere/other.map" > /dev/null || ! grep -q 'foo map' "$d/out/foo.exe.map"; then
    echo "place map: FAILED: foo.map was not placed beside foo.exe, which is the name the build script writes"; exit 1
  fi
  rm -f "$d/out/foo.exe.map"
  if ! bash "$0" "$d/out/foo.exe" "$d/out/foo.exe.map" "$d/elsewhere/foo.exe.map" > /dev/null || ! grep -q 'foo exe map' "$d/out/foo.exe.map"; then
    echo "place map: FAILED: foo.exe.map was not placed beside foo.exe"; exit 1
  fi
  rm -f "$d/out/foo.exe.map"
  if bash "$0" "$d/out/foo.exe" "$d/out/foo.exe.map" "$d/elsewhere/other.map" > /dev/null; then
    echo "place map: FAILED: a map named after a different image was placed beside this one"; exit 1
  fi
  # The case the order exists for: a caller names the image without `.exe` while both names exist on disk, which is what an
  # MSYS host reports when the file it has is `foo.exe`. The destination has to be `bare.exe.map`, and under the order this
  # script had before entry 845 it was `bare.map` - so this case fails for the reason the order is there, on a host where
  # both names exist and the choice is visible (docs/DECISIONS.md entry 846).
  : >"$d/out/bare"
  : >"$d/out/bare.exe"
  printf 'bare map\n' >"$d/elsewhere/bare.map"
  if ! bash "$0" "$d/out/bare" - "$d/elsewhere/bare.map" > /dev/null || [ ! -f "$d/out/bare.exe.map" ]; then
    echo "place map: FAILED: an image named without .exe, with both names on disk, did not get its map at bare.exe.map"; exit 1
  fi
  if [ -f "$d/out/bare.map" ]; then
    echo "place map: FAILED: the destination was bare.map, which is the name a reader of a .exe module never asks for"; exit 1
  fi
  echo "place map: foo.map and foo.exe.map are both placed beside foo.exe, demo.map beside demo, another image's map is not, and an image named without .exe is decided by the file that exists"
  exit 0
fi

image=${1:?usage: place-example-map.sh <image> [<destination>] [<candidate>...]}
shift
# A row names the example target rather than the file, because the file's name is the host's business: on Windows the image
# is `<target>.exe` and everywhere else it is `<target>`. The `.exe` name is tested first, and that order is the whole
# point: on an MSYS host `[ -f luanti_value ]` answers yes for a file named `luanti_value.exe`, so testing the bare name
# first leaves the image named `luanti_value` and the destination comes out `luanti_value.map`, which is not the name the
# resolver reads for that module (docs/DECISIONS.md entry 845).
if [ -f "$image.exe" ]; then
  image=$image.exe
fi
# The destination is always the image's own name with `.map` appended, which is what `scripts/fault-functions.py` reads. A
# caller that wants that name and has candidates to offer says so with `-` in the destination position, so the default is
# computed from the image the script decided on rather than from a name the caller passed.
if [ "${1:-}" = "-" ]; then
  # The dash means "the default destination". A caller that passes it and a placement that took it as a filename would
  # write a file named `-` in the repository root, which is what happened the first time this argument was used
  # (docs/DECISIONS.md entry 846).
  destination=$image.map
  shift
else
  destination=${1:-$image.map}
  if [ $# -gt 0 ]; then
    shift
  fi
fi

base=$(basename "$image")
stripped=${base%.exe}
if [ $# -gt 0 ]; then
  candidates=$*
else
  candidates=$(
    {
      find target -name "$base.map" 2> /dev/null
      find target -name "$stripped.map" 2> /dev/null
    } | head -10
  )
fi

for candidate in $candidates; do
  case "$(basename "$candidate")" in
    "$base.map" | "$stripped.map")
      if cp -f "$candidate" "$destination"; then
        echo "place map: $destination from $candidate"
        exit 0
      fi
      ;;
  esac
done
echo "place map: none of the maps written is this image's ($base), so no map was placed beside $image"
exit 1
