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
  # The case a restored build cache leaves behind: a map already at the destination that nobody named as a candidate. It
  # must not be reported as placed, because its bytes are from another build and the resolver would name a function from
  # that build (docs/DECISIONS.md entry 847).
  # The case a restored build cache leaves behind, and it has to be under `target` because that is where the script's own
  # search looks: a stale map anywhere else takes the branch that finds nothing at all, which is a different case and the
  # one that let this go untested (docs/DECISIONS.md entry 847).
  stale_dir=target/place-self-test-$$
  mkdir -p "$stale_dir"
  printf 'stale map from another build\n' > "$stale_dir/stale.exe.map"
  : > "$stale_dir/stale.exe"
  stale_out=$(bash "$0" "$stale_dir/stale.exe" 2>&1) || true
  printf '%s\n' "$stale_out" | sed 's/^/place map: self-test: /'
  if bash "$0" "$stale_dir/stale.exe" > /dev/null 2>&1; then
    rm -rf "$stale_dir"
    echo "place map: FAILED: a map the search found at the destination, with no candidate named, was reported as placed"; exit 1
  fi
  if ! grep -q 'was not verified' <<<"$stale_out"; then
    rm -rf "$stale_dir"
    echo "place map: FAILED: the stale destination was refused without saying it was not verified"; exit 1
  fi
  rm -rf "$stale_dir"
  # The acceptance branch, which until now only a person had run: the caller names the destination as its own candidate,
  # which is the one case where the bytes there are known to be the bytes it asked for. A branch only a person has run is
  # the branch that is wrong when it matters (docs/DECISIONS.md entry 848).
  : > "$d/out/again.exe"
  printf 'again map\n' > "$d/elsewhere/again.map"
  if ! bash "$0" "$d/out/again.exe" - "$d/elsewhere/again.map" > /dev/null; then
    echo "place map: FAILED: the first placement of again.map did not happen, so the acceptance case has nothing to accept"; exit 1
  fi
  accept_out=$(bash "$0" "$d/out/again.exe" - "$d/out/again.exe.map" 2>&1) || true
  printf '%s\n' "$accept_out" | sed 's/^/place map: self-test: /'
  if ! grep -q 'is already in place' <<<"$accept_out"; then
    echo "place map: FAILED: a caller that named the destination as its own candidate was not told it is already in place"; exit 1
  fi
  if ! grep -q 'sha256' <<<"$accept_out"; then
    echo "place map: FAILED: the acceptance line carries no digest, so a stale map would be invisible in the log"; exit 1
  fi
  if [ -f "$d/out/bare.map" ]; then
    echo "place map: FAILED: the destination was bare.map, which is the name a reader of a .exe module never asks for"; exit 1
  fi
  echo "place map: foo.map and foo.exe.map are both placed beside foo.exe, demo.map beside demo, another image's map is not, an image named without .exe is decided by the file that exists, and a map already at the destination that nobody named is not reported as placed"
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
# Whether the caller named the candidates or the search produced them. The two are not the same evidence: a path the search
# found can be the destination itself, and reporting that as "the caller named it" is a sentence that is false about its
# own run (docs/DECISIONS.md entry 847).
named=0
if [ $# -gt 0 ]; then
  named=1
  candidates=$*
else
  candidates=$(
    {
      find target -name "$base.map" 2> /dev/null
      find target -name "$stripped.map" 2> /dev/null
    } | head -10
  )
fi

already_there=0
for candidate in $candidates; do
  # The destination is one of the names a search finds, so a run that placed the map once and looked again offers the copy
  # back as its own source: `cp` refuses that as the same file and prints an error in front of the real line, which is what
  # the second placement call did on the Windows run of 2026-12-29. Skipping it is not the whole answer: a caller whose
  # only candidate is the destination was then told no map was placed while the map sat in place, which is a false absence
  # and worse than the error it replaced (docs/DECISIONS.md entry 847).
  if [ "$candidate" = "$destination" ]; then
    already_there=1
    continue
  fi
  case "$(basename "$candidate")" in
    "$base.map" | "$stripped.map")
      if cp -f "$candidate" "$destination"; then
        echo "place map: $destination from $candidate"
        exit 0
      fi
      ;;
  esac
done
# A map already at the destination is only reported as placed when the caller named it as its own candidate: that is the
# one case where the bytes there are known to be the bytes it asked for. A destination nobody named is not proof of
# anything - a restored build cache leaves a map from another build at exactly that path, and accepting it would let the
# fault record resolve an address against the wrong image and print a wrong function name as an answer. A false red is
# cheaper than a wrong symbol name (docs/DECISIONS.md entry 847).
if [ "$already_there" = 1 ] && [ "$named" = 1 ] && [ -f "$destination" ]; then
  echo "place map: $destination is already in place: sha256 $(sha256sum "$destination" | cut -d' ' -f1), $(wc -c < "$destination" | tr -d ' ') byte(s), and the caller named that path as its own candidate"
  exit 0
fi
if [ -f "$destination" ]; then
  echo "place map: the map beside $image was not verified: $destination is sha256 $(sha256sum "$destination" | cut -d' ' -f1), $(wc -c < "$destination" | tr -d ' ') byte(s), and no candidate the caller named has those bytes, so a map from another build would be accepted as this image's"
  exit 1
fi
echo "place map: none of the maps written is this image's ($base), so no map was placed beside $image"
exit 1
