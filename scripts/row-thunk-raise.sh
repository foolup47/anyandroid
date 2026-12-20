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
# What the control has to show is that the run did not survive a withheld FDE: the terminate line appeared and the guest's
# catch never ran, so nothing came back. The status is recorded rather than demanded, because a host ends an uncaught throw
# with its own number - Windows gives 127 where a Linux abort gives 134 - and asserting Linux's number on every host was
# this row failing on a correct control (docs/DECISIONS.md entry 477).
control_terminated=0
grep -qF "terminate called after throwing an instance of 'int'" <<<"$control" && control_terminated=1
control_caught=0
if grep -qF "unwind-guest: throw across: catch entered" <<<"$control"; then control_caught=1; fi
if grep -qF "guest_throw_across returned" <<<"$control"; then control_caught=1; fi
if [ "$control_rc" -eq 0 ]; then
  fail "the exception was caught with the thunk's FDE not registered, so the registration is not what made it cross"
elif [ "$control_terminated" -ne 1 ]; then
  fail "the run with the FDE withheld ended with status $control_rc without the terminate line, so what the throw did is not recorded"
elif [ "$control_caught" -eq 1 ]; then
  fail "the run with the FDE withheld printed the catch line or a returned value, so something caught the throw without the FDE"
else
  echo "thunk raise: with the thunk's FDE withheld the walk stopped at the thunk, the throw terminated with status $control_rc, and the guest's catch never ran"
  if [ "$control_rc" -eq 134 ]; then
    echo "thunk raise: status 134 is the abort an uncaught throw gives on this host"
  else
    echo "thunk raise: this host ends an uncaught throw with status $control_rc rather than the 134 a Linux abort gives, and the terminate line with no catch is what this check reads"
  fi
fi
# The premise the fallback rests on, measured rather than inferred: one line written through the guest's own write(2) and
# nothing else. If it arrives, this host services that syscall and the fallback has something to measure. If it does not,
# the fallback cannot be measured here and says so - and on Linux, where the syscall path is the one this tree has always
# had, a silent probe is a broken write path and fails the row instead of becoming a skip. The old version inferred the
# premise from the fallback's own empty output, which would have turned exactly that regression into a green skip
# (docs/DECISIONS.md entry 478).
probe_out=$(THUNK_RAISE_SYSCALL_PROBE=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && probe_rc=0 || probe_rc=$?
ran=$((ran + 1))
write_serviced=0
probe_ran=1
if grep -qF "unwind-guest: syscall probe: a line through the guest's own write(2)" <<<"$probe_out"; then
  write_serviced=1
  echo "thunk raise: the guest's own write(2) is serviced on this host, because the probe's line written through it arrived"
elif [ "$probe_rc" -eq 3 ]; then
  # The probe did not run, which is a different fact from a probe that ran and found nothing. The two are kept apart in
  # every line below, because a skip that says "measured" when nothing was measured attributes an answer to a question
  # nobody asked the host (docs/DECISIONS.md entry 479).
  probe_ran=0
  echo "thunk raise: the guest's own write(2): skipped, the probe could not run at all because the guest exports no guest_write_via_syscall, so this host's write path is not measured here"
elif [ "$platform" = "Linux" ]; then
  fail "the probe wrote one line through the guest's own write(2) on Linux and it did not arrive, so the guest's write path is broken on a host that services it"
else
  echo "thunk raise: the guest's own write(2) is not serviced on this host, because the probe's line written through it did not arrive - that is the gap entry 476 names"
fi
# The Linux arm proved able to fire: a guest whose probe writes to a descriptor nothing reads must read as not serviced, so
# a broken write path turns the row red instead of turning the fallback into a green skip - which is the regression the old
# inference would have hidden (docs/DECISIONS.md entry 478).
ran=$((ran + 1))
# The stub is an ELF guest, so the arm that uses it is a skip on a host whose compiler writes another object format - with
# that reason, and without pretending the arm ran (docs/DECISIONS.md entry 479).
if ! command -v g++ >/dev/null 2>&1 || ! compiler_writes_elf "$work"; then
  echo "thunk raise: the probe's Linux arm: skipped, this host's compiler does not produce an ELF object, so a guest it builds is not the shape this row measures"
else
sed 's/"D"(2L), "S"(text)/"D"(9L), "S"(text)/' fixtures/thunk/unwind-guest.cpp > "$work/stub.cpp"
if cmp -s fixtures/thunk/unwind-guest.cpp "$work/stub.cpp"; then
  fail "the stub mutation changed nothing, so the probe's Linux arm is not proved able to fire"
elif ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$work/stub.so" "$work/stub.cpp" 2>"$work/stub.err"; then
  cat "$work/stub.err"
  fail "the stub guest did not build, so the probe's Linux arm is not proved able to fire"
else
  stub_out=$(THUNK_RAISE_SYSCALL_PROBE=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$work/stub.so" 2>&1) || true
  if grep -qF "unwind-guest: syscall probe: a line through the guest's own write(2)" <<<"$stub_out"; then
    fail "a guest whose probe writes to a descriptor nothing reads still printed the probe line, so the measurement cannot tell serviced from not"
  else
    echo "thunk raise: a guest whose probe writes to a descriptor nothing reads prints no probe line, so the Linux arm can fire and a broken write path is red rather than a skip"
  fi
fi
fi
# The decision itself, both ways: this host's compiler writes ELF, and a compiler that writes another format does not read
# as one. Without the second half the skip above could be a sentence about a host nobody showed it on.
ran=$((ran + 1))
mkdir -p "$work/fakecc"
cat > "$work/fakecc/gcc" <<'FAKE'
#!/bin/sh
prev=""
out=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then out=$a; fi
  prev=$a
done
case " $* " in
  *" -c "*) printf 'MZ' > "$out"; exit 0;;
esac
exit 1
FAKE
chmod +x "$work/fakecc/gcc"
real_elf=0
compiler_writes_elf "$work" && real_elf=1
fake_elf=0
CC="$work/fakecc/gcc" compiler_writes_elf "$work" && fake_elf=1
if [ "$fake_elf" != 0 ]; then
  fail "a compiler that writes another object format is read as writing ELF, so the skip above does not rest on a measurement"
elif [ "$platform" = "Linux" ] && [ "$real_elf" != 1 ]; then
  fail "this host is Linux and its compiler was not read as writing ELF, so the decision is wrong about the host it runs on"
elif [ "$real_elf" = 1 ]; then
  echo "thunk raise: the ELF-compiler decision reads this host's compiler as writing ELF and a compiler that writes another format as not, so the skip above rests on a measurement"
else
  echo "thunk raise: the ELF-compiler decision reads this host's compiler as not writing ELF, which is why the arm above skipped, and a compiler that writes another format as not either"
fi
# The fallback: with no writer installed the same facts still print through the guest's own write syscall, which is what
# makes the writer an addition rather than a replacement (docs/DECISIONS.md entry 476).
ran=$((ran + 1))
if [ "$probe_ran" = 0 ]; then
  echo "thunk raise: the no-writer fallback: skipped, the write-path question was not measured on this host because the syscall probe could not run, so the fallback cannot be decided here - the probe's own line above says why, and the gap is named in entry 476"
elif [ "$write_serviced" = 0 ]; then
  echo "thunk raise: the no-writer fallback: skipped, the probe measured that this host does not service a guest's write(2), so the fallback cannot be measured here - the gap is named in entry 476 and belongs to the libc and syscall surface"
else
  fallback=$(THUNK_RAISE_NO_WRITER=1 cargo run -q -p anyandroid-native --example thunk_raise -- "$guest" 2>&1) && fallback_rc=0 || fallback_rc=$?
  fallback_written=$(sed -n 's/^thunk-raise: the guest wrote \([0-9][0-9]*\) line(s) through the writer this probe installed$/\1/p' <<<"$fallback" | tail -1)
  if [ "$fallback_rc" -eq 0 ] && grep -qF "unwind-guest: throw across: catch entered" <<<"$fallback" \
     && [ "${fallback_written:-none}" = "0" ]; then
    echo "thunk raise: with no writer installed the same facts printed through the guest's own write syscall, and the probe counted none through a writer"
  else
    fail "the run with no writer installed did not print the facts through the guest's own write syscall: status $fallback_rc, lines through a writer ${fallback_written:-none}"
  fi
fi
# The two skip cases are kept apart by wording, so the wording is checked: a guest that exports no probe entry point must
# produce the "was not measured" line and never the "the probe measured" one (docs/DECISIONS.md entry 479).
if [ -z "${THUNK_RAISE_NO_SELFTEST:-}" ] && command -v g++ >/dev/null 2>&1 && compiler_writes_elf "$work"; then
  ran=$((ran + 1))
  sed 's/guest_write_via_syscall/guest_write_via_syscall_absent/' fixtures/thunk/unwind-guest.cpp > "$work/noprobe.cpp"
  if cmp -s fixtures/thunk/unwind-guest.cpp "$work/noprobe.cpp"; then
    fail "the no-probe mutation changed nothing, so the two skip wordings are not proved to differ"
  elif ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$work/noprobe.so" "$work/noprobe.cpp" 2>"$work/noprobe.err"; then
    cat "$work/noprobe.err"
    fail "the guest without a probe entry point did not build, so the two skip wordings are not proved to differ"
  else
    noprobe=$(THUNK_RAISE_NO_SELFTEST=1 THUNK_RAISE_GUEST="$work/noprobe.so" bash "$0" 2>&1) || true
    if grep -qF "the write-path question was not measured on this host" <<<"$noprobe" \
       && ! grep -qF "the probe measured that this host does not service" <<<"$noprobe"; then
      echo "thunk raise: with a guest that exports no probe entry point the fallback says the question was not measured and never says the probe measured anything"
    else
      fail "the two skip wordings are not kept apart: a guest with no probe entry point produced $(grep -c 'the probe measured that this host does not service' <<<"$noprobe") measured sentence(s)"
    fi
  fi
fi
echo "thunk raise: verdict - $ran check(s) ran, ${failures} failed"
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk raise: the guest's own unwinder crossed the thunk, caught the value it threw and ran a destructor on the way, and the registration is what let it"
