#!/bin/bash
# Do the guest's own three facts print when the throw crosses a thunk we inserted?
#
# Item 10 of A4, and the row the stage owes: a guest that carries its own unwinder raises, the walk crosses a thunk whose
# frame only the FDE we emit and register describes, and the catch inside the guest reports that it was entered, that the
# value which crossed is the value thrown, and that a destructor ran during the unwind. The control is the same run with
# the registration withheld, which must not catch anything (docs/DECISIONS.md entry 460).
#
# Linux is the companion here and not the substitute: the frame our FDE describes is in the host's text on both platforms
# and the lookup that reaches it is the guest's registered list on both, but only a Windows run measures the platform the
# hazard belongs to, and it runs against a guest it did not build: the fixture job builds the guest and uploads it, this
# job downloads it, and both print its sha256 so the two runs are shown to measure the same bytes.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
failures=0
fail() { echo "thunk raise: FAILED: $1"; failures=$((failures + 1)); }
# Where the guest comes from: built here on a host with a C++ compiler for the ELF target, or handed over by the job that
# built it. Either way its sha256 is printed here, and when the hand-off states the sha256 it built, a guest whose bytes
# differ is a failure - the two runs have to be shown to measure the same guest and not a guest of the same name
# (docs/DECISIONS.md entry 461).
guest=${THUNK_RAISE_GUEST:-$out/unwind-guest-static.so}
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    # A Windows host has no C++ compiler for the guest's ELF target and no libstdc++ or libgcc for it, so the guest that
    # carries its own unwinder is built by the fixture job and handed over as an artifact. A run that finds none says so
    # rather than measuring something else.
    if [ ! -f "$guest" ]; then
      fail "there is no guest at $guest and this host cannot build one, so nothing was measured; the fixture job hands it over and this run found none"
      echo "thunk raise: verdict - 0 check(s) ran, ${failures} failed"
      exit 1
    fi
    echo "thunk raise: this host cannot build the guest, so the one it measures is the artifact at $guest"
    ;;
  *)
    if [ -n "${THUNK_RAISE_GUEST:-}" ]; then
      # A handed-over guest is never written to: the whole point of the sha256 below is that the file measured is the file
      # that was handed over, and a row that rebuilt into that path would compare its own fresh build with the number the
      # other job recorded (docs/DECISIONS.md entry 462).
      echo "thunk raise: a guest was handed over at $guest, so this run measures it and builds nothing"
    elif ! command -v g++ >/dev/null 2>&1; then
      fail "no g++ on this host, so the guest that carries its own unwinder cannot be built and nothing is measured"
      echo "thunk raise: verdict - 0 check(s) ran, ${failures} failed"
      exit 1
    elif ! build=$(g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$guest" fixtures/thunk/unwind-guest.cpp 2>&1); then
      printf '%s\n' "$build" | sed 's/^/  /'
      fail "the guest did not build"
      echo "thunk raise: verdict - 0 check(s) ran, ${failures} failed"
      exit 1
    else
      # Only the branch that built says it built: the line used to sit after the whole if/elif chain and print "built
      # ... with g++" on a run that was handed a guest and compiled nothing, which is a line that reads like a
      # measurement and is not one (docs/DECISIONS.md entry 463).
      echo "thunk raise: built $guest with $(g++ --version | head -1), statically linked against libstdc++ and libgcc"
    fi
    ;;
esac
guest_sha=$(sha256sum "$guest" | cut -d' ' -f1)
echo "thunk raise: the guest is $guest, $(stat -c %s "$guest") bytes, sha256 $guest_sha"
if [ -n "${THUNK_RAISE_GUEST_SHA256:-}" ]; then
  if [ "$guest_sha" = "$THUNK_RAISE_GUEST_SHA256" ]; then
    echo "thunk raise: the guest's sha256 is the one the job that built it recorded, so both runs measured the same bytes"
  else
    fail "the guest here has sha256 $guest_sha and the job that built it recorded $THUNK_RAISE_GUEST_SHA256, so these two runs did not measure the same bytes"
  fi
else
  echo "thunk raise: no sha256 was handed over, so this run states its guest's bytes without comparing them to another run's"
fi
# The throw, with the thunk's FDE registered through the guest's own __register_frame_info.
run=$(cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && rc=0 || rc=$?
printf '%s\n' "$run" | sed 's/^/  /'
ran=1
if [ "$rc" -ne 0 ]; then
  fail "the throw did not finish: status $rc, and the output above says where it stopped"
fi
for fact in "unwind-guest: throw across: catch entered" \
            "unwind-guest: throw across: value crossed 4242" \
            "unwind-guest: throw across: destructors run 1"; do
  ran=$((ran + 1))
  if grep -qF "$fact" <<<"$run"; then
    echo "thunk raise: the guest printed: $fact"
  else
    fail "the guest did not print: $fact"
  fi
done
ran=$((ran + 1))
if grep -qF "thunk-raise: guest_throw_across returned 4242" <<<"$run"; then
  echo "thunk raise: the guest's own catch returned the value it caught"
else
  fail "the guest's own catch did not return 4242"
fi
# The lines came through the writer this probe installs, not through a syscall the host may not service: the guest counts
# what it handed over and the probe prints the count, so "the writer was used" is a number rather than an assumption
# (docs/DECISIONS.md entry 476).
ran=$((ran + 1))
written=$(sed -n 's/^thunk-raise: the guest wrote \([0-9][0-9]*\) line(s) through the writer this probe installed$/\1/p' <<<"$run" | tail -1)
if [ -n "$written" ] && [ "$written" -gt 0 ]; then
  echo "thunk raise: the guest wrote $written line(s) through the writer this probe installed, so the facts it reports need no syscall of its own"
else
  fail "the guest wrote no line through the writer this probe installed, so its facts came from its own write syscall and a host that does not service one would print nothing"
fi
# The lookup, printed by the guest's own _Unwind_Find_FDE: our FDE for a pc inside the thunk's frame, nothing for the
# first byte past it. A walk that crossed the thunk by accident would not carry these two answers.
ran=$((ran + 1))
if grep -qE "the guest's own _Unwind_Find_FDE for 0x[0-9a-f]+ answered 0x[0-9a-f]+" <<<"$run" \
   && grep -qE "the guest's own _Unwind_Find_FDE for 0x[0-9a-f]+ answered 0x0$" <<<"$run"; then
  echo "thunk raise: the guest's own lookup found our FDE inside the thunk's range and nothing past it"
else
  fail "the guest's own lookup did not answer both ways, so the FDE it walked with is not this row's"
fi
# The control: the same run with the registration withheld must not catch anything.
control=$(THUNK_RAISE_NO_REGISTER=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && control_rc=0 || control_rc=$?
printf '%s\n' "$control" | sed 's/^/  control: /'
ran=$((ran + 1))
if [ "$control_rc" -eq 0 ]; then
  fail "the exception was caught with the thunk's FDE not registered, so the registration is not what made it cross"
elif [ "$control_rc" -ne 134 ]; then
  fail "the run with the FDE withheld ended with status $control_rc, not the abort (134) an uncaught throw gives"
elif ! grep -qF "terminate called after throwing an instance of 'int'" <<<"$control"; then
  fail "the run with the FDE withheld ended with status $control_rc without the terminate line, so what the throw did is not recorded"
elif grep -qF "unwind-guest: throw across: catch entered" <<<"$control"; then
  fail "the run with the FDE withheld printed the catch line"
else
  echo "thunk raise: with the thunk's FDE withheld the walk stopped at the thunk and the throw terminated with status $control_rc"
fi
# The fallback: with no writer installed the same facts still print through the guest's own write syscall, which is what
# makes the writer an addition rather than a replacement (docs/DECISIONS.md entry 476).
fallback=$(THUNK_RAISE_NO_WRITER=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && fallback_rc=0 || fallback_rc=$?
ran=$((ran + 1))
fallback_written=$(sed -n 's/^thunk-raise: the guest wrote \([0-9][0-9]*\) line(s) through the writer this probe installed$/\1/p' <<<"$fallback" | tail -1)
if [ "$fallback_rc" -eq 0 ] && grep -qF "unwind-guest: throw across: catch entered" <<<"$fallback" \
   && [ "${fallback_written:-none}" = "0" ]; then
  echo "thunk raise: with no writer installed the same facts printed through the guest's own write syscall, and the probe counted none through a writer"
else
  fail "the run with no writer installed did not print the facts through the guest's own write syscall: status $fallback_rc, lines through a writer ${fallback_written:-none}"
fi
echo "thunk raise: verdict - $ran check(s) ran, ${failures} failed"
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk raise: the guest's own unwinder crossed the thunk, caught the value it threw and ran a destructor on the way, and the registration is what let it"
