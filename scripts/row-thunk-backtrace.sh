#!/bin/bash
# Does the guest's own walker produce a backtrace that crosses the thunk, on both hosts?
#
# The half A4's definition names and no row measured (docs/DECISIONS.md entry 480). The hazard is a walk that stops at a
# thunk we inserted, and the row that existed for it, `scripts/row-thunk-cfi.sh`, walks from the host's side with the
# host's `_Unwind_Backtrace` and runs on Linux only. So this row is the guest's own walk, run from the guest's frame on the
# far side of the thunk, with every frame named by the guest itself: at least one frame in the guest below the thunk, the
# thunk's own bytes, at least one frame in the guest above it, and at least one frame above that outside the guest.
#
# The control is the same walk with the thunk's FDE withheld: the walk has to stop at the thunk, so the frames above it are
# missing. The row reads that difference rather than a status, and prints both lists.
#
# Two things the first version of this row took on trust, both closed in entry 481. First, that the walker is the guest's:
# a name answered by an import is a name the guest does not provide, so the row reads the built guest with `nm` and requires
# `_Unwind_Backtrace` and `_Unwind_GetIP` to be defined in it and not imported by it. Second, that a frame above the thunk is
# outside the guest: "above the thunk, outside the guest" used to be the collector's default bucket, so a frame it could not
# place counted as outside the guest by the absence of a tag. The row now tests each frame's IP against the guest's own
# segments the loader mapped it with and reads the frame only when that test says outside, and it prints which test decided it.
#
# Each of the two is proved able to fail: a guest built to import the walker must be refused by the symbol check, and a frame
# tagged "outside the guest" whose IP is inside the guest's mapping must be refused by the mapping check.
#
# Both hosts: this is a `step`, and on Windows it measures the guest the fixture job built and handed over, printing the
# sha256 on both sides the way the throw row does.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
# How many checks ran and how many could not run, so the verdict carries the gap as a number instead of leaving it in the
# middle of the log. A check that cannot run on this host is not a failure, and a verdict that only appears when something
# fails is the same defect one level down: a passing run has to say what it did not do (docs/DECISIONS.md entry 528).
ran=0
notrun=0
fail() { echo "thunk backtrace: FAILED: $1"; failures=$((failures + 1)); ran=$((ran + 1)); }
guest=${THUNK_RAISE_GUEST:-$out/unwind-guest-static.so}
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    if [ ! -f "$guest" ]; then
      fail "there is no guest at $guest and this host cannot build one, so nothing was measured; the fixture job hands it over and this run found none"
      echo "thunk backtrace: verdict - $ran check(s) ran, ${failures} failed, $notrun not run"
      exit 1
    fi
    echo "thunk backtrace: this host cannot build the guest, so the one it measures is the artifact at $guest"
    ;;
  *)
    if [ -n "${THUNK_RAISE_GUEST:-}" ]; then
      echo "thunk backtrace: a guest was handed over at $guest, so this run measures it and builds nothing"
    elif ! command -v g++ >/dev/null 2>&1; then
      fail "no g++ on this host, so the guest cannot be built and nothing is measured"
      echo "thunk backtrace: verdict - $ran check(s) ran, ${failures} failed, $notrun not run"
      exit 1
    elif ! build=$(g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$guest" fixtures/thunk/unwind-guest.cpp 2>&1); then
      printf '%s\n' "$build" | sed 's/^/  /'
      fail "the guest did not build"
      echo "thunk backtrace: verdict - $ran check(s) ran, ${failures} failed, $notrun not run"
      exit 1
    else
      echo "thunk backtrace: built $guest with $(g++ --version | head -1), statically linked against libstdc++ and libgcc"
    fi
    ;;
esac
guest_sha=$(sha256sum "$guest" | cut -d' ' -f1)
echo "thunk backtrace: the guest is $guest, $(stat -c %s "$guest") byte(s), sha256 $guest_sha"
if [ -n "${THUNK_RAISE_GUEST_SHA256:-}" ]; then
  if [ "$guest_sha" = "$THUNK_RAISE_GUEST_SHA256" ]; then
    echo "thunk backtrace: the guest's sha256 is the one the job that built it recorded, so both runs measured the same bytes"
  else
    fail "the guest here has sha256 $guest_sha and the job that built it recorded $THUNK_RAISE_GUEST_SHA256, so these two runs did not measure the same bytes"
  fi
else
  echo "thunk backtrace: no sha256 was handed over, so this run states its guest's bytes without comparing them to another run's"
fi

# The walker has to be the guest's own: defined in the built guest, not imported by it. `--defined-only` and
# `--undefined-only` are the discipline the symbol checks settled on, and a versioned import (`_Unwind_Backtrace@GCC_3.3`) is
# the same import once the version is stripped.
defined_in() { grep -qx "$2" <<<"$(nm --defined-only "$1" 2>/dev/null | awk '{ print $NF }' | sed 's/@.*$//')"; }
imported_by() { grep -qx "$2" <<<"$(nm -D --undefined-only "$1" 2>/dev/null | awk '{ print $NF }' | sed 's/@.*$//')"; }
# The same check as a silent status, so the mutation can ask it about another file without its complaints being counted.
walker_check() {
  local file=$1 name
  for name in _Unwind_Backtrace _Unwind_GetIP; do
    defined_in "$file" "$name" || return 1
    if imported_by "$file" "$name"; then return 1; fi
  done
  return 0
}
walker_is_the_guest_s() {
  local file=$1 label=$2 name bad=0
  for name in _Unwind_Backtrace _Unwind_GetIP; do
    if defined_in "$file" "$name"; then
      echo "thunk backtrace: $label defines $name itself, so a frame reported through it came from the guest's own code"
    else
      fail "$label does not define $name, so the walker answering as the guest's is not the guest's"
      bad=1
    fi
    if imported_by "$file" "$name"; then
      fail "$label imports $name, so the guest forwards the walker instead of providing it"
      bad=1
    fi
  done
  return $bad
}
if ! command -v nm >/dev/null 2>&1; then
  notrun=$((notrun + 1)); echo "thunk backtrace: skip - no nm on this host, so whether the guest defines its own walker was not measured here"
elif ! nm --defined-only "$guest" >/dev/null 2>&1; then
  notrun=$((notrun + 1)); echo "thunk backtrace: skip - nm cannot read $guest on this host, so whether the guest defines its own walker was not measured here"
else
  walker_is_the_guest_s "$guest" "the guest" || true
  # Proved able to fail: a guest built to import the walker has to be refused by the same check.
  if ! command -v g++ >/dev/null 2>&1; then
    notrun=$((notrun + 1)); echo "thunk backtrace: skip - no g++ on this host, so the guest that imports the walker was not built and the symbol check's mutation was not run"
  elif g++ -shared -fPIC -o "$work/unwind-guest-imported.so" fixtures/thunk/unwind-guest.cpp 2>"$work/imported.err"; then
    if walker_check "$work/unwind-guest-imported.so"; then
      fail "the symbol check passed a guest built to import the walker, so it cannot fail for the reason it names"
    else
      echo "thunk backtrace: mutation - a guest built to import the walker was refused by the same check, so the check can fail for the reason it names"
    fi
  else
    sed 's/^/  /' "$work/imported.err"
    notrun=$((notrun + 1)); echo "thunk backtrace: skip - the guest that imports the walker did not build here, so the symbol check's mutation was not run"
  fi
  # Proved able to fail on the definition half alone: a guest whose symbol table has been stripped neither defines the
  # walker nor imports it, so the import test cannot catch it and only the definition test can.
  if ! command -v strip >/dev/null 2>&1; then
    notrun=$((notrun + 1)); echo "thunk backtrace: skip - no strip on this host, so the stripped guest was not made and the definition half's mutation was not run"
  elif cp "$guest" "$work/unwind-guest-stripped.so" && strip --strip-all "$work/unwind-guest-stripped.so" 2>/dev/null; then
    if walker_check "$work/unwind-guest-stripped.so"; then
      fail "the symbol check passed a guest whose symbols were stripped, so its definition half cannot fail for the reason it names"
    else
      echo "thunk backtrace: mutation - a guest whose symbols were stripped was refused by the same check, so the definition half can fail on its own"
    fi
  else
    notrun=$((notrun + 1)); echo "thunk backtrace: skip - the stripped copy of the guest could not be made here, so the definition half's mutation was not run"
  fi
fi

frames() { sed -n 's/^thunk-raise: guest frame \([0-9][0-9]*\) ip 0x[0-9a-f]* in \(.*\), and its address is \(inside\|outside\) the guest.s mapping$/\1 \2/p' <<<"$1"; }
outside_the_guest() {
  # Counted, not `grep -q`: this script runs under `pipefail`, and `grep -c` exits 1 when it counts nothing, which would turn
  # "no frame is outside" into a pipeline failure rather than an answer.
  local found
  found=$(grep -cE '^thunk-raise: guest frame [0-9]+ ip 0x[0-9a-f]+ in above the thunk, outside the guest, and its address is outside the guest.s mapping$' <<<"$1") || found=0
  [ "${found:-0}" -ge 1 ]
}
mapping_of() { sed -n "s/^thunk-raise: the guest's own mapping is \(0x[0-9a-f]*\.\.0x[0-9a-f]*\).*/\1/p" <<<"$1"; }
in_frames() {
  awk -v want="$2" '{ name = $0; sub(/^[0-9]+ /, "", name); if (name == want) found = 1 } END { exit found ? 0 : 1 }' <<<"$(frames "$1")"
}

# The lines a walk prints are a view of it, not the check: this script runs under `pipefail`, and a walk that printed nothing
# to match made `grep` exit 1, which ended the row at the pipeline and skipped the verdict - the silence the verdict exists to
# end, one level up (docs/DECISIONS.md entry 528). So the match is counted first, and a walk with nothing to show says so
# rather than saying nothing.
show_walk() {
  local text=$1 label=$2 pattern=$3 matched
  matched=$(grep -cE "$pattern" <<<"$text") || matched=0
  if [ "${matched:-0}" -gt 0 ]; then
    grep -E "$pattern" <<<"$text" | sed "s/^/  $label/"
  else
    echo "  ${label}this walk printed no line the row reads ($pattern), so there is nothing to show here and the verdict below says what was not checked"
  fi
}

# The walk with the thunk's FDE registered, which is the measurement.
walk=$(THUNK_RAISE_WALK=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && walk_rc=0 || walk_rc=$?
show_walk "$walk" "" '^thunk-raise: (the guest.s own walker|guest frame|guest_throw_across)'
if [ "$walk_rc" -ne 0 ]; then
  fail "the walk did not finish: status $walk_rc"
fi
# Which walker produced the frames: the guest's own, counted by the guest and reported through its own entry point.
if grep -qE "^thunk-raise: the guest's own walker reported [1-9][0-9]* frame\(s\)" <<<"$walk"; then
  ran=$((ran + 1))
  echo "thunk backtrace: the frames below came from the guest's own _Unwind_Backtrace, reported through guest_walk_count, and the host's own walk is not on this path"
else
  fail "the guest's own walker reported no frames, so what ran is not the walk this row is about"
fi
# The three sides of the thunk, each named by the guest.
if in_frames "$walk" "guest_far"; then
  ran=$((ran + 1))
  echo "thunk backtrace: the walk named a frame in the guest below the thunk: guest_far"
else
  fail "the walk named no frame in guest_far, so it did not start in the guest's frame below the thunk"
fi
if in_frames "$walk" "the thunk"; then
  ran=$((ran + 1))
  echo "thunk backtrace: the walk named the thunk's own frame"
else
  fail "the walk named no frame in the thunk, so it did not cross it"
fi
if in_frames "$walk" "guest_throw_across"; then
  ran=$((ran + 1))
  echo "thunk backtrace: the walk named a frame in the guest above the thunk: guest_throw_across"
else
  fail "the walk named no frame in guest_throw_across, so it stopped at the thunk instead of crossing it"
fi
# Outside the guest is a mapping test, not the absence of a tag: the frame's IP has to fall outside the range the guest's own
# PT_LOAD segments cover. The row says which test decided it.
if outside_the_guest "$walk"; then
  ran=$((ran + 1))
  echo "thunk backtrace: the walk named a frame above the thunk whose IP is outside the guest's own mapping $(mapping_of "$walk"), tested against the segments the loader mapped it with rather than against the absence of a tag, so it left the guest and kept going"
else
  fail "the walk named no frame above the thunk whose IP is outside the guest's mapping, so it did not reach the host's own frames"
fi
# Proved able to fail: a frame tagged "outside the guest" whose IP is inside the guest's mapping - the old default bucket -
# has to be refused by the same test.
mutated=$(THUNK_RAISE_WALK=1 THUNK_RAISE_WALK_MUTATE=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && mutated_rc=0 || mutated_rc=$?
if [ "$mutated_rc" -ne 0 ]; then
  fail "the mutation run did not finish: status $mutated_rc"
elif outside_the_guest "$mutated"; then
  fail "a frame tagged outside the guest whose IP is inside the guest's mapping passed the mapping test, so the test cannot fail for the reason it names"
else
  echo "thunk backtrace: mutation - a frame tagged outside the guest whose IP is inside the guest's mapping was refused, so the mapping test can fail for the reason it names"
fi

# The control: the same walk with the thunk's FDE withheld. It has to stop at the thunk, which is what says the FDE is what
# makes the walk work - not a status, the frames that are missing.
control=$(THUNK_RAISE_WALK=1 THUNK_RAISE_WALK_ONLY=1 THUNK_RAISE_NO_REGISTER=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && control_rc=0 || control_rc=$?
show_walk "$control" "control: " '^thunk-raise: (the guest.s own walker|guest frame)'
if [ "$control_rc" -ne 0 ]; then
  fail "the control did not finish: status $control_rc"
fi
if in_frames "$control" "guest_far"; then
  ran=$((ran + 1))
  echo "thunk backtrace: the control's walk started in the guest's frame below the thunk, so it measured the same thing up to the thunk"
else
  fail "the control's walk named no frame in guest_far, so it did not measure the same walk up to the thunk"
fi
if in_frames "$control" "guest_throw_across" || in_frames "$control" "above the thunk, outside the guest"; then
  fail "with the thunk's FDE withheld the walk still named a frame above the thunk, so the registration is not what makes it cross"
else
  ran=$((ran + 1))
  echo "thunk backtrace: with the thunk's FDE withheld the walk stopped at the thunk and named nothing above it, so the registration is what lets it cross"
fi
if [ "$failures" -ne 0 ]; then
  echo "thunk backtrace: verdict - $ran check(s) ran, $failures failed, $notrun not run"
  exit 1
fi
echo "thunk backtrace: the guest's own walker, defined in the guest and not imported by it, crossed the thunk on $platform and named the frames on both sides - guest_far, the thunk, guest_throw_across and a host frame whose IP is outside the guest's own mapping - and with the thunk's FDE withheld it stopped at the thunk"
# The verdict, printed on every run and not only on a failing one: how many checks ran, how many failed, how many
# could not run. The not-run count is the number the Windows summary was missing.
echo "thunk backtrace: verdict - $ran check(s) ran, $failures failed, $notrun not run"
