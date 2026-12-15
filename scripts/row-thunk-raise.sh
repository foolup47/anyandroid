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
# hazard belongs to. That run needs a guest it did not build - a Linux-built guest handed over as an artifact - so this
# row declares a skip on Windows with that reason, counted with the gate's other skips, and the artifact hand-off turns it
# into a real Windows check.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
failures=0
fail() { echo "thunk raise: FAILED: $1"; failures=$((failures + 1)); }
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    # A declared skip, not a failure: a Windows host has no C++ compiler for the guest's ELF target and no libstdc++ or
    # libgcc for it, so the guest carrying its own unwinder cannot be built here at all. The Windows check becomes real
    # when the Linux job's guest arrives as an artifact, and until then a red row would redden gate-windows for every
    # bundle over a hand-off that is not in this one (docs/DECISIONS.md entry 460).
    echo "thunk raise: skipped, this host has no C++ compiler for the guest's ELF target and no libstdc++ or libgcc for it, so the guest that carries its own unwinder cannot be built here; it arrives as an artifact from the Linux job - this row needs Linux"
    exit 0
    ;;
esac
if ! command -v g++ >/dev/null 2>&1; then
  fail "no g++ on this host, so the guest that carries its own unwinder cannot be built and nothing is measured"
  echo "thunk raise: verdict - 0 check(s) ran, ${failures} failed"
  exit 1
fi
if ! build=$(g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/unwind-guest-static.so" fixtures/thunk/unwind-guest.cpp 2>&1); then
  printf '%s\n' "$build" | sed 's/^/  /'
  fail "the guest did not build"
  echo "thunk raise: verdict - 0 check(s) ran, ${failures} failed"
  exit 1
fi
echo "thunk raise: built $out/unwind-guest-static.so ($(stat -c %s "$out/unwind-guest-static.so") bytes) with $(g++ --version | head -1), statically linked against libstdc++ and libgcc"
# The throw, with the thunk's FDE registered through the guest's own __register_frame_info.
run=$(cargo run -q -p anyandroid-native --example thunk_raise -- "$out/unwind-guest-static.so" 2>&1) && rc=0 || rc=$?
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
control=$(THUNK_RAISE_NO_REGISTER=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$out/unwind-guest-static.so" 2>&1) && control_rc=0 || control_rc=$?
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
echo "thunk raise: verdict - $ran check(s) ran, ${failures} failed"
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk raise: the guest's own unwinder crossed the thunk, caught the value it threw and ran a destructor on the way, and the registration is what let it"
