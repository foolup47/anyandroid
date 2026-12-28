#!/usr/bin/env bash
# Does the link that builds a harness example write its symbol map beside the image? (docs/DECISIONS.md entry 835.)
#
# 832 set RUSTFLAGS so the example links would write a map, and the first run after it produced a map only for the shim,
# whose build asks for one explicitly. Every example link wrote none, and nothing said so: the upload step reported "no
# files were found" into a job that was already red. So this script builds the example itself, keeps the build's own words,
# and then looks - and it establishes its own premise first, because a build that printed no rustc invocation for this
# example never linked, and a script that reports the flag missing about a build that never linked is the defect this
# project keeps removing.
set -uo pipefail
cd "$(dirname "$0")/.."
name=${1:-p0_control}

# Place the map beside the image, the way `scripts/shim-publish.sh` places the shim's, and only when the map is named after
# this image: a map of a different image beside this one is worse than none, because the resolver would name a function from
# the wrong binary (docs/DECISIONS.md entry 840).
# The build script names the map after the example target, so on Windows it writes `p0_control.map` beside an image named
# `p0_control.exe`, and the resolver reads the image path with `.map` appended. Both names are this image's map, and a
# comparison that accepts only one of them rejects the example's own map and reports a link problem that does not exist
# (docs/DECISIONS.md entry 842).
place_map() {
  local image=$1 map=$2
  shift 2
  local base stripped candidate
  base=$(basename "$image")
  stripped=${base%.exe}
  for candidate in "$@"; do
    case "$(basename "$candidate")" in
      "$base.map"|"$stripped.map")
        cp -f "$candidate" "$map" && return 0
        ;;
    esac
  done
  return 1
}

if [ "$name" = "--self-test" ]; then
  # The placement is the one part of this script testable without a Windows link: a map written somewhere else, named after
  # the image, has to end up beside it, and a map named after a different image must not be copied over it.
  d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
  mkdir -p "$d/out" "$d/elsewhere"
  # Three cases, because Windows is the host where the name matters: an image without `.exe` takes a map named after it; an
  # image named `foo.exe` takes both `foo.map` (what the build script writes) and `foo.exe.map` (what a linker appending
  # `.map` to the image name writes); and neither of them takes a map named after another image.
  : >"$d/out/demo"
  printf 'demo map\n' >"$d/elsewhere/demo.map"
  printf 'foo map\n' >"$d/elsewhere/foo.map"
  printf 'foo exe map\n' >"$d/elsewhere/foo.exe.map"
  printf 'other map\n' >"$d/elsewhere/other.map"
  : >"$d/out/foo.exe"
  if ! place_map "$d/out/demo" "$d/out/demo.map" "$d/elsewhere/demo.map" "$d/elsewhere/other.map" || ! grep -q 'demo map' "$d/out/demo.map"; then
    echo "example map: FAILED: the placement did not copy the map named after the image"; exit 1
  fi
  rm -f "$d/out/demo.map"
  if ! place_map "$d/out/foo.exe" "$d/out/foo.exe.map" "$d/elsewhere/foo.map" "$d/elsewhere/other.map" || ! grep -q 'foo map' "$d/out/foo.exe.map"; then
    echo "example map: FAILED: the placement did not copy foo.map beside foo.exe, which is the name the build script writes"; exit 1
  fi
  rm -f "$d/out/foo.exe.map"
  if ! place_map "$d/out/foo.exe" "$d/out/foo.exe.map" "$d/elsewhere/foo.exe.map" || ! grep -q 'foo exe map' "$d/out/foo.exe.map"; then
    echo "example map: FAILED: the placement did not copy foo.exe.map beside foo.exe"; exit 1
  fi
  rm -f "$d/out/foo.exe.map"
  if place_map "$d/out/foo.exe" "$d/out/foo.exe.map" "$d/elsewhere/other.map"; then
    echo "example map: FAILED: a map named after a different image was placed beside this one"; exit 1
  fi
  echo "example map: foo.map and foo.exe.map are both placed beside foo.exe, demo.map beside demo, and another image's map is not"
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
log="$work/build.log"
# The time reference for the maps found below is the build's own start, not the image's: the link is forced by deleting the
# image, so the image that exists afterwards is newer than the map a stale link left behind and the comparison would be
# between the wrong two things.
stamp="$work/started"
: >"$stamp"
# The verbosity is at `-vv` so the rustc invocation is in the log in full, since that is the line that carries
# `-C link-arg`. The link is forced deliberately: the row that calls this script builds the example quietly before it, so a
# plain build would find the target fresh, print no rustc invocation, and leave this script reporting a cause it never saw.
for stale in "target/debug/examples/$name.exe" "target/debug/examples/$name"; do
  if [ -f "$stale" ]; then rm -f "$stale" "$stale.map"; fi
done
# Removing the image is not enough: cargo's fingerprint is on the crate, not on the example's output, so it reports Fresh
# and nothing links. The example's own source is touched instead, which changes no content - git still sees a clean file -
# and makes cargo rebuild the example and therefore link it. The premise check below is what proves the touch worked.
example_src="crates/native/examples/$name.rs"
if [ -f "$example_src" ]; then touch "$example_src"; fi
cargo build -vv -p anyandroid-native --example "$name" >"$log" 2>&1 || {
  echo "example map: FAILED: $name did not build, and cargo's own words are:"
  tail -5 "$log" | sed 's/^/example map:   /'
  exit 1
}
# The premise, checked rather than assumed: the log has to hold this example's own rustc invocation. Without it the build
# was fresh, nothing linked, and nothing this script prints below would be about a link at all.
crate_line=$(grep -F -- "--crate-name $name" "$log" | head -1)
if [ -z "$crate_line" ]; then
  echo "example map: the build this script watched printed no rustc invocation for $name, so nothing linked and this run says nothing about the flag"
  tail -3 "$log" | sed 's/^/example map:   /'
  exit 1
fi
image=""
for candidate in "target/debug/examples/$name.exe" "target/debug/examples/$name"; do
  if [ -f "$candidate" ]; then image=$candidate; break; fi
done
if [ -z "$image" ]; then
  echo "example map: FAILED: the build linked $name and there is no image under target/debug/examples, so this script cannot say where a map would go"
  exit 1
fi
map="$image.map"
if [ -f "$map" ]; then
  echo "example map: $image has $map beside it, $(wc -c <"$map" | tr -d ' ') byte(s), written by the link that wrote the image"
  exit 0
fi
echo "example map: $image has no map beside it, so a fault record's return addresses cannot be named from this build"
echo "example map: the environment this script was given holds RUSTFLAGS=${RUSTFLAGS:-<unset>}"
# The flag is looked for on the example's own rustc line and nowhere else: the log holds whatever a build script echoed,
# and a dependency's own `/MAP` would otherwise be quoted as this example's.
# A `case` rather than a pipeline into `grep -q`: the reader can exit before the writer finishes, and this tree refuses a
# pipeline that can die of a closed pipe (docs/DECISIONS.md entry 835).
case "$crate_line" in
  *link-arg=/MAP*|*/MAPINFO*)
    echo "example map: the example's own rustc invocation carries the map flag, so it reached the compiler"
    ;;
  *)
    echo "example map: the example's own rustc invocation carries no map flag, so the variable did not reach this build"
    ;;
esac
# Every map written under the target directory since the build started: a map somewhere else means the flag arrived and the
# path is wrong, and no map anywhere means it did not arrive. cargo never prints the linker's own command line for a binary
# link, so that line is not quoted and the linker's silence about `/MAP` is not read as an answer either way.
# The placement looks for the image's own map by name and nothing else: a broad list truncated to ten would let the map fall
# outside the window on a build that writes more than ten, and the instrument would then report the map missing while it sat
# in the tree (docs/DECISIONS.md entry 841). The broad list stays, for the sentence that says what was written.
exact=$(
  {
    find target -name "$(basename "$image").map" -newer "$stamp" 2>/dev/null
    find target -name "$(basename "${image%.exe}").map" -newer "$stamp" 2>/dev/null
  } | head -5
)
found=$(find target -name '*.map' -newer "$stamp" 2>/dev/null | head -10)
if [ -n "$found" ]; then
  echo "example map: maps written since this build started, under the target directory:"
  printf '%s\n' "$found" | sed 's/^/example map:   /'
  if place_map "$image" "$map" $exact; then
    echo "example map: the map the link wrote has been placed beside the image at $map, which is where the resolver and the artifact look"
    exit 0
  fi
  echo "example map: so the flag arrived and the map landed away from the image, and none of the maps written is this example's"
elif [ -n "$exact" ]; then
  # A map with the image's own name exists and the placement did not take it: that is a defect in this script rather than a
  # fact about the build, and it says so instead of blaming the link (docs/DECISIONS.md entry 841).
  echo "example map: the image's own map is in the tree at $exact and the placement did not take it, which is a defect in this instrument"
  exit 1
else
  echo "example map: no map was written anywhere under the target directory since this build started, so the flag produced no map at any path"
fi
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*)
    echo "example map: FAILED: a Windows link wrote no map beside its image, and this job's artifact depends on it"
    exit 1
    ;;
esac
echo "example map: this host's link writes no MSVC map, so the assertion is the Windows job's to fail and this host only names what the build was given"
exit 0
