#!/usr/bin/env bash
# A1's relocation half, first slice: what kinds the objects carry and whether the loader takes every one (entry 316).
#
# Two populations: the A1 fixture, which is what we emit, and the pinned Dolphin object, which is what a released APK
# carries. They are printed side by side and the kinds the real object has that the fixture does not are named - that
# list is the order of work for the rest of A1.
#
# The disposition is the loader's own: `crates/loader/examples/relocation_verdict.rs` parses the object and says
# whether it took it or refused a kind by name. A kind the loader neither applies nor refuses by name fails this row.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "a1 relocations" "builds an ELF fixture with the host cc and reads the pinned object with the loader"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

set +e
bash scripts/loader-fixture.sh target/loader-fixture > /tmp/a1-relocations-fixture.log 2>&1
rc=$?
set -e
if [ "$rc" = 3 ]; then
  echo "a1 relocations: skipped, no C compiler on this host can produce an ELF"
  cat /tmp/a1-relocations-fixture.log
  exit 0
fi
[ "$rc" = 0 ] || { echo "a1 relocations: the fixture was not built; the compiler's own error is above"; cat /tmp/a1-relocations-fixture.log; exit 1; }

fixture=target/loader-fixture/liba1fixture.so
bash scripts/android-object.sh > /dev/null || { echo "a1 relocations: could not fetch the pinned object"; exit 1; }
real=target/android-object/libmain.so
[ -f "$real" ] || { echo "a1 relocations: no object at $real after fetching it"; exit 1; }

verdict() {
  cargo run -q -p anyandroid-loader --example relocation_verdict -- "$1" 2>&1 | tail -1
}
fixture_verdict=$(verdict "$fixture")
real_verdict=$(verdict "$real")
echo "a1 relocations: the loader's verdict on the fixture: $fixture_verdict"
echo "a1 relocations: the loader's verdict on the pinned object: $real_verdict"

out=$(mktemp); trap 'rm -f "$out"' EXIT
python3 scripts/relocation-census.py "$fixture" "$real" \
  --verdict "$fixture=$fixture_verdict" --verdict "$real=$real_verdict" | tee "$out"

# A reader that saw only one of the two readings would report a kind the other never saw, so a disagreement is a failure
# and not a footnote.
if grep -q 'DIFFERENT from the sections' "$out"; then
  echo "a1 relocations: the section walk and the dynamic table disagree about how many relocations the object has"
  exit 1
fi
# Every kind in the pinned object has to be applied: a refusal there is a port defect with a name.
case "$real_verdict" in
  parsed*) ;;
  *)
    echo "a1 relocations: the loader refused the pinned object: $real_verdict"
    exit 1
    ;;
esac
if grep -q 'no verdict was given' "$out"; then
  echo "a1 relocations: a population was measured with no verdict, so its disposition column says nothing"
  exit 1
fi
# The extra kinds are the stage's output, printed as a list a reader can act on.
extra=$(sed -n 's/^relocation-census: kinds in .* does not carry: //p' "$out")
echo "a1 relocations: the kinds the pinned object carries that the fixture does not: $extra"
if [ -z "$extra" ]; then
  echo "a1 relocations: the comparison printed no line, so the two populations were not compared"
  exit 1
fi
