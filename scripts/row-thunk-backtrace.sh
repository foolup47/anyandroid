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
# Both hosts: this is a `step`, and on Windows it measures the guest the fixture job built and handed over, printing the
# sha256 on both sides the way the throw row does.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
fail() { echo "thunk backtrace: FAILED: $1"; failures=$((failures + 1)); }
guest=${THUNK_RAISE_GUEST:-$out/unwind-guest-static.so}
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    if [ ! -f "$guest" ]; then
      fail "there is no guest at $guest and this host cannot build one, so nothing was measured; the fixture job hands it over and this run found none"
      echo "thunk backtrace: verdict - 0 check(s) ran, ${failures} failed"
      exit 1
    fi
    echo "thunk backtrace: this host cannot build the guest, so the one it measures is the artifact at $guest"
    ;;
  *)
    if [ -n "${THUNK_RAISE_GUEST:-}" ]; then
      echo "thunk backtrace: a guest was handed over at $guest, so this run measures it and builds nothing"
    elif ! command -v g++ >/dev/null 2>&1; then
      fail "no g++ on this host, so the guest cannot be built and nothing is measured"
      echo "thunk backtrace: verdict - 0 check(s) ran, ${failures} failed"
      exit 1
    elif ! build=$(g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$guest" fixtures/thunk/unwind-guest.cpp 2>&1); then
      printf '%s\n' "$build" | sed 's/^/  /'
      fail "the guest did not build"
      echo "thunk backtrace: verdict - 0 check(s) ran, ${failures} failed"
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

frames() { sed -n 's/^thunk-raise: guest frame \([0-9][0-9]*\) ip 0x[0-9a-f]* in \(.*\)$/\1 \2/p' <<<"$1"; }
in_frames() {
  awk -v want="$2" '{ name = $0; sub(/^[0-9]+ /, "", name); if (name == want) found = 1 } END { exit found ? 0 : 1 }' <<<"$(frames "$1")"
}

# The walk with the thunk's FDE registered, which is the measurement.
walk=$(THUNK_RAISE_WALK=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && walk_rc=0 || walk_rc=$?
printf '%s\n' "$walk" | grep -E '^thunk-raise: (the guest.s own walker|guest frame|guest_throw_across)' | sed 's/^/  /'
if [ "$walk_rc" -ne 0 ]; then
  fail "the walk did not finish: status $walk_rc"
fi
# Which walker produced the frames: the guest's own, counted by the guest and reported through its own entry point.
if grep -qE "^thunk-raise: the guest's own walker reported [1-9][0-9]* frame\(s\)" <<<"$walk"; then
  echo "thunk backtrace: the frames below came from the guest's own _Unwind_Backtrace, reported through guest_walk_count, and the host's own walk is not on this path"
else
  fail "the guest's own walker reported no frames, so what ran is not the walk this row is about"
fi
# The three sides of the thunk, each named by the guest.
if in_frames "$walk" "guest_far"; then
  echo "thunk backtrace: the walk named a frame in the guest below the thunk: guest_far"
else
  fail "the walk named no frame in guest_far, so it did not start in the guest's frame below the thunk"
fi
if in_frames "$walk" "the thunk"; then
  echo "thunk backtrace: the walk named the thunk's own frame"
else
  fail "the walk named no frame in the thunk, so it did not cross it"
fi
if in_frames "$walk" "guest_throw_across"; then
  echo "thunk backtrace: the walk named a frame in the guest above the thunk: guest_throw_across"
else
  fail "the walk named no frame in guest_throw_across, so it stopped at the thunk instead of crossing it"
fi
if in_frames "$walk" "above the thunk, outside the guest"; then
  echo "thunk backtrace: the walk named a frame above the thunk outside the guest, so it left the guest and kept going"
else
  fail "the walk named no frame above the thunk outside the guest, so it did not reach the host's own frames"
fi

# The control: the same walk with the thunk's FDE withheld. It has to stop at the thunk, which is what says the FDE is what
# makes the walk work - not a status, the frames that are missing.
control=$(THUNK_RAISE_WALK=1 THUNK_RAISE_WALK_ONLY=1 THUNK_RAISE_NO_REGISTER=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && control_rc=0 || control_rc=$?
printf '%s\n' "$control" | grep -E '^thunk-raise: (the guest.s own walker|guest frame)' | sed 's/^/  control: /'
if [ "$control_rc" -ne 0 ]; then
  fail "the control did not finish: status $control_rc"
fi
if in_frames "$control" "guest_far"; then
  echo "thunk backtrace: the control's walk started in the guest's frame below the thunk, so it measured the same thing up to the thunk"
else
  fail "the control's walk named no frame in guest_far, so it did not measure the same walk up to the thunk"
fi
if in_frames "$control" "guest_throw_across" || in_frames "$control" "above the thunk, outside the guest"; then
  fail "with the thunk's FDE withheld the walk still named a frame above the thunk, so the registration is not what makes it cross"
else
  echo "thunk backtrace: with the thunk's FDE withheld the walk stopped at the thunk and named nothing above it, so the registration is what lets it cross"
fi
if [ "$failures" -ne 0 ]; then
  echo "thunk backtrace: verdict - $failures check(s) failed"
  exit 1
fi
echo "thunk backtrace: the guest's own walker crossed the thunk on $platform and named the frames on both sides - guest_far, the thunk, guest_throw_across and a host frame above them - and with the thunk's FDE withheld it stopped at the thunk"
