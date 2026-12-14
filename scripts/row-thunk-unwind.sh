#!/bin/bash
# What a guest that unwinds sees at a boundary we inserted.
#
# A4 inserts thunks between System V and Windows calling conventions, and the hazard in the plan is a guest that unwinds
# across one. Before a thunk exists, the answer has to be measured rather than assumed. This row builds a guest whose
# exported function raises a C++ exception (fixtures/thunk/unwind-guest.cpp) and asks this tree's loader to load it, two
# ways, and prints the frontier line that says what stands in the way (docs/DECISIONS.md entries 399 and 404).
#
# What it requires, and what it must not (entry 344's rule): the row asserts that the guest did not load and that the
# symbol the loader stopped at is not one we have already fixed. It never asserts which symbol that is, because the
# answer depends on the C library the row runs on: the same tree stops at dl_iterate_phdr@GLIBC_2.2.5 on glibc 2.35 and
# at __isoc23_strtoul@GLIBC_2.38 on glibc 2.38, and a row that named one of them was red on the other's host. The list
# below grows as fixes land, so a regression to a symbol we fixed turns this row red and a host that stops somewhere new
# does not. The frontier line carries the host's C library version, because our hosts now differ.
set -u
cd "$(dirname "$0")/.." || exit 1
out=target/thunk
mkdir -p "$out"
glibc=$(ldd --version 2>/dev/null | head -1 | sed 's/.*GLIBC[^0-9]*\([0-9][0-9.]*\).*/\1/')
[ -n "$glibc" ] || glibc="unknown"
# The symbols this tree has already answered for a statically linked C++ guest: a guest that stops at one of these has
# gone backwards, and that is the only case this row fails on.
fixed=(
  "stdout@GLIBC_2.2.5"
  "stderr@GLIBC_2.2.5"
  "stdin@GLIBC_2.2.5"
  "dl_iterate_phdr@GLIBC_2.2.5"
)
if ! command -v g++ >/dev/null 2>&1; then
  echo "thunk unwind: no g++ on PATH, so the fixture cannot be built and nothing is measured"
  exit 1
fi
# What a load failure stopped at, read out of the loader's own message rather than assumed.
#
# A load can fail in more than one shape, and this stage will produce the other one next: a symbol the resolver cannot
# find reads `symbol: X@GLIBC is undefined`, while a relocation it refuses reads `a thread-local relocation at 0x.. against
# X but ...`. Reading only the first shape made the second one an empty symbol, which the row reported as a failure to
# measure rather than as the stop it was. So the row prints the loader's own sentence either way, and the fixed list is
# consulted only when the message names a symbol (docs/DECISIONS.md entry 405).
stop_line() {
  sed -n 's/.*the guest did not load: //p' <<<"$1" | head -1
}
named_symbol() {
  sed -n 's/.*symbol: \([^ ]*\) is undefined.*/\1/p' <<<"$1" | head -1
}
refused_target() {
  sed -n 's/.*relocation at \(0x[0-9a-f]*\) against \([^ ,]*\).*/\2/p' <<<"$1" | head -1
}
is_fixed() {
  local sym=$1 f
  for f in "${fixed[@]}"; do
    [ "$sym" = "$f" ] && return 0
  done
  return 1
}
if ! g++ -shared -fPIC -o "$out/unwind-guest.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the fixture did not compile"
  exit 1
fi
echo "thunk unwind: built $out/unwind-guest.so ($(stat -c %s "$out/unwind-guest.so") bytes) from fixtures/thunk/unwind-guest.cpp"
dynamic=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest.so" 2>&1)
printf '%s\n' "$dynamic" | sed 's/^/  /'
if ! grep -qF 'the guest did not load' <<<"$dynamic"; then
  echo "thunk unwind: the dynamically linked guest loaded, so this row is measuring a different question than it records"
  exit 1
fi
dynamic_stop=$(stop_line "$dynamic")
if [ -z "$dynamic_stop" ]; then
  echo "thunk unwind: the dynamically linked guest did not load and the loader printed no reason, so nothing was measured"
  exit 1
fi
echo "thunk unwind: the dynamically linked guest stopped at: $dynamic_stop"
dynamic_sym=$(named_symbol "$dynamic")
[ -n "$dynamic_sym" ] || dynamic_sym=$(refused_target "$dynamic")
if [ -n "$dynamic_sym" ] && is_fixed "$dynamic_sym"; then
  echo "thunk unwind: the dynamically linked guest stopped at $dynamic_sym, which this tree has already answered: that is a regression, not a frontier"
  exit 1
fi
if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/unwind-guest-static.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the statically linked fixture did not compile"
  exit 1
fi
static_out=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest-static.so" 2>&1)
static_rc=$?
printf '%s\n' "$static_out" | sed 's/^/  /'
# The statically linked guest loads now, and the two things A4 exists to measure are measured here: the frames its own
# unwinder can see, and what a throw does when it reaches the boundary this tree inserted (docs/DECISIONS.md entry 406).
if ! grep -qF 'the guest did not load' <<<"$static_out"; then
  if ! grep -qE 'unwind-guest: frame [0-9]+ ip 0x' <<<"$static_out"; then
    echo "thunk unwind: the statically linked guest loaded and its walk reported no frame at all"
    exit 1
  fi
  # The first frame has to be inside the guest's own mapping, or the walk is reading a different object.
  base=$(sed -n 's/.*the guest is mapped at 0x\([0-9a-f]*\) for \([0-9]*\) bytes.*/\1 \2/p' <<<"$static_out" | head -1)
  if [ -z "$base" ]; then
    echo "thunk unwind: the probe did not print where the guest is mapped, so the frame cannot be checked against it"
    exit 1
  fi
  first=$(sed -n 's/.*unwind-guest: frame 0 ip 0x\([0-9a-f]*\).*/\1/p' <<<"$static_out" | head -1)
  if [ -z "$first" ]; then
    echo "thunk unwind: the walk's first frame is not frame 0 with an address, so nothing was compared"
    exit 1
  fi
  if ! awk -v ip="0x$first" -v b="0x${base%% *}" -v n="${base##* }" 'BEGIN { exit !(strtonum(ip) >= strtonum(b) && strtonum(ip) < strtonum(b) + n) }'; then
    echo "thunk unwind: the walk's first frame is outside the guest's own mapping, so the bias it walked with is not this object's"
    exit 1
  fi
  # The throw reaches the boundary and the C++ runtime's answer is measured rather than assumed: no handler across a
  # frame we inserted, so it terminates. A throw that starts unwinding past this line is a different measurement.
  # The guest's unwinder has to be shown healthy on its own side before a boundary measurement means anything: a throw
  # and a catch entirely inside the guest walks four of its own frames and returns the value (docs/DECISIONS.md entry 407).
  if ! grep -qF 'unwind-guest: caught 42 inside the guest after walking 4 frame(s) of its own' <<<"$static_out"; then
    echo "thunk unwind: a throw caught inside the guest did not walk four frames and return 42, so the unwinder is not healthy and nothing about the boundary is measured"
    exit 1
  fi
  # What the guest's unwinder can see of our stack, measured rather than assumed: the probe calls it through five of its
  # own frames (main, level_one, level_two, level_three and the call into the guest), and the walk reports two - its own
  # frame and one host frame - and stops there (docs/DECISIONS.md entry 407).
  walk_frames=$(sed -n 's/.*the guest.s walk reported \([0-9]*\) frame(s).*/\1/p' <<<"$static_out" | head -1)
  if [ -z "$walk_frames" ]; then
    echo "thunk unwind: the probe did not say how many frames the guest's walk reported, so the boundary is not measured"
    exit 1
  fi
  if [ "$walk_frames" -ne 2 ]; then
    echo "thunk unwind: the guest's walk reported $walk_frames frames on a five-deep stack of ours; this row records two, so either the stack or the unwinder changed"
    exit 1
  fi
  if ! grep -qF "terminate called after throwing an instance of 'int'" <<<"$static_out"; then
    echo "thunk unwind: the throw from the statically linked guest neither terminated nor was reported"
    exit 1
  fi
  if [ "$static_rc" -ne 134 ]; then
    echo "thunk unwind: the throw ended the process with status $static_rc, not the abort (134) the terminate path gives"
    exit 1
  fi
  static_short="a throw caught inside the guest after 4 of its own frames, a walk that sees 2 frames of a stack five of ours deep, and a throw across the boundary that terminates"
else
  static_stop=$(stop_line "$static_out")
  echo "thunk unwind: the statically linked guest stopped at: $static_stop"
  static_sym=$(named_symbol "$static_out")
  [ -n "$static_sym" ] || static_sym=$(refused_target "$static_out")
  if [ -n "$static_sym" ] && is_fixed "$static_sym"; then
    echo "thunk unwind: the statically linked guest stopped at $static_sym, which this tree has already answered: that is a regression, not a frontier"
    exit 1
  fi
  static_short=${static_sym:-$static_stop}
fi
# A versioned import of a name this tree's table carries: the loader binds it and records that the version was not
# honoured, and the row reads that line (docs/DECISIONS.md entry 402).
if ! cc -shared -fPIC -o "$out/versioned-guest.so" fixtures/thunk/versioned-guest.c; then
  echo "thunk unwind: the versioned fixture did not compile"
  exit 1
fi
versioned=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/versioned-guest.so" 2>&1)
printf '%s\n' "$versioned" | grep -E 'resolution .*memcpy' | sed 's/^/  /'
if ! grep -qF 'memcpy@GLIBC_2.2.5 <- the host table, version not honoured' <<<"$versioned"; then
  echo "thunk unwind: the versioned import was not bound with the version recorded as not honoured"
  exit 1
fi
dynamic_short=${dynamic_sym:-$dynamic_stop}
echo "thunk unwind: frontier on glibc $glibc - the dynamically linked guest still does not load and stops at $dynamic_short, and the statically linked one loads and measures $static_short; neither is a symbol this tree has already answered (${fixed[*]})"
