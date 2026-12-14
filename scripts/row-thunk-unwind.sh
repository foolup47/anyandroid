#!/bin/bash
# What a guest that unwinds sees at a boundary we inserted.
#
# A4 inserts thunks between System V and Windows calling conventions, and the hazard in the plan is a guest that unwinds
# across one. This row builds a guest whose exported function raises a C++ exception (fixtures/thunk/unwind-guest.cpp) and
# asks this tree's loader to load it, two ways, then measures what it can see (docs/DECISIONS.md entries 399, 404, 406,
# 407 and 408).
#
# What it requires, and what it must not (entry 344's rule): the row asserts what this tree does - that every name the
# object imports is answered, that a guest which loads has a walk whose first frame is inside its own mapping, that a
# throw across the boundary terminates - and it never asserts which symbol a host stopped at, how many frames a walk
# reports, or which host it is running on. The frontier line is assembled from what the run did, because a line written in
# advance prints the same story whether or not it happened (entry 408).
set -u
cd "$(dirname "$0")/.." || exit 1
out=target/thunk
mkdir -p "$out"
glibc=$(ldd --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+' | tail -1)
[ -n "$glibc" ] || glibc="unknown"
# The symbols this tree has already answered for a guest: a load that stops at one of these has gone backwards, and that
# is the only case in which a load failure is a regression rather than a frontier.
fixed=(
  "stdout@GLIBC_2.2.5"
  "stderr@GLIBC_2.2.5"
  "stdin@GLIBC_2.2.5"
  "dl_iterate_phdr@GLIBC_2.2.5"
  "__tls_get_addr@GLIBC_2.3"
  "__sprintf_chk@GLIBC_2.3.4"
  "__isoc23_strtoul@GLIBC_2.38"
)
# The frontier line is printed on every run, pass or fail, and it is assembled from the branches the run took. A run that
# dies early prints "not measured" for the half it did not reach rather than a sentence written in advance (entry 409).
dynamic_words="not measured"
static_words="not measured"
frontier_printed=0
print_frontier() {
  [ "$frontier_printed" = 1 ] && return
  frontier_printed=1
  echo "thunk unwind: frontier on glibc $glibc, measured here - the dynamically linked guest $dynamic_words; the statically linked guest $static_words"
}
trap print_frontier EXIT
if ! command -v g++ >/dev/null 2>&1; then
  echo "thunk unwind: no g++ on PATH, so the fixture cannot be built and nothing is measured"
  exit 1
fi
stop_line() { sed -n 's/.*the guest did not load: //p' <<<"$1" | head -1; }
named_symbol() { sed -n 's/.*symbol: \([^ ]*\) is undefined.*/\1/p' <<<"$1" | head -1; }
refused_target() { sed -n 's/.*relocation at \(0x[0-9a-f]*\) against \([^ ,]*\).*/\2/p' <<<"$1" | head -1; }
is_fixed() {
  local sym=$1 f
  for f in "${fixed[@]}"; do
    [ "$sym" = "$f" ] && return 0
  done
  return 1
}
# What this tree does not answer for an object, all of it in one run: one bundle answers a family, not a name (entry 408).
unanswered_for() {
  local object=$1 label=$2 report
  report=$(cargo run -q -p anyandroid-native --example unanswered -- "$object" 2>&1)
  printf '%s\n' "$report" | sed 's/^/  /'
  if ! grep -q 'and 0 are unanswered by this tree' <<<"$report"; then
    echo "thunk unwind: the $label guest imports names this tree does not answer, listed above with the count in the first line"
    return 1
  fi
  return 0
}
# A load that failed: the frontier is the stop, unless the stop is a symbol this tree has already answered.
frontier_of() {
  local text=$1 label=$2 stop sym
  stop=$(stop_line "$text")
  if [ -z "$stop" ]; then
    echo "thunk unwind: the $label guest did not load and the loader printed no reason, so nothing was measured" >&2
    return 1
  fi
  echo "thunk unwind: the $label guest stopped at: $stop" >&2
  sym=$(named_symbol "$text")
  [ -n "$sym" ] || sym=$(refused_target "$text")
  if [ -n "$sym" ] && is_fixed "$sym"; then
    echo "thunk unwind: the $label guest stopped at $sym, which this tree has already answered: that is a regression, not a frontier" >&2
    return 1
  fi
  printf '%s\n' "${sym:-$stop}"
}
if ! g++ -shared -fPIC -o "$out/unwind-guest.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the fixture did not compile"
  exit 1
fi
echo "thunk unwind: built $out/unwind-guest.so ($(stat -c %s "$out/unwind-guest.so") bytes) from fixtures/thunk/unwind-guest.cpp"
if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/unwind-guest-static.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the statically linked fixture did not compile"
  exit 1
fi
echo "thunk unwind: built $out/unwind-guest-static.so ($(stat -c %s "$out/unwind-guest-static.so") bytes), statically linked against libstdc++ and libgcc"

# The dynamically linked guest: its whole unanswered set, which is a frontier and not a gate. This row's measurement is
# the statically linked guest, so a list here is printed and carried into the frontier line rather than stopping the row
# (entry 408). It is not skipped either: the count is in the line.
dynamic_unanswered=$(cargo run -q -p anyandroid-native --example unanswered -- "$out/unwind-guest.so" 2>&1)
printf '%s\n' "$dynamic_unanswered" | sed 's/^/  /'
dynamic_count=$(sed -n 's/.*and \([0-9]*\) are unanswered by this tree.*/\1/p' <<<"$dynamic_unanswered" | head -1)
if [ -z "$dynamic_count" ]; then
  echo "thunk unwind: the census of the dynamically linked guest printed no count, so nothing was measured about it"
  exit 1
fi
dynamic=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest.so" 2>&1)
printf '%s\n' "$dynamic" | sed 's/^/  /'
if grep -qF 'the guest did not load' <<<"$dynamic"; then
  dynamic_short=$(frontier_of "$dynamic" "dynamically linked") || exit 1
  dynamic_words="does not load: $dynamic_count name(s) unanswered, and the load stops at $dynamic_short"
else
  dynamic_short=$(sed -n 's/.*the guest.s walk reported \([0-9]*\) frame(s).*/\1/p' <<<"$dynamic" | head -1)
  dynamic_words="loads and its walk reports ${dynamic_short:-no} frame(s)"
fi

# The statically linked guest: the same, and this is the one that measures the boundary.
static_unanswered=$(cargo run -q -p anyandroid-native --example unanswered -- "$out/unwind-guest-static.so" 2>&1)
printf '%s\n' "$static_unanswered" | sed 's/^/  /'
static_count=$(sed -n 's/.*and \([0-9]*\) are unanswered by this tree.*/\1/p' <<<"$static_unanswered" | head -1)
if [ -z "$static_count" ]; then
  echo "thunk unwind: the census of the statically linked guest printed no count, so nothing was measured about it"
  exit 1
fi
static_out=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest-static.so" 2>&1)
static_rc=$?
printf '%s\n' "$static_out" | sed 's/^/  /'
if grep -qF 'the guest did not load' <<<"$static_out"; then
  static_short=$(frontier_of "$static_out" "statically linked") || exit 1
  static_words="does not load: $static_count name(s) unanswered, and the load stops at $static_short"
else
  # The unwinder has to be shown healthy on its own side: a throw and a catch entirely inside the guest.
  if ! grep -qE 'unwind-guest: caught 42 inside the guest after walking [0-9]+ frame\(s\) of its own' <<<"$static_out"; then
    echo "thunk unwind: a throw caught inside the guest did not return 42, so the unwinder is not healthy and nothing about the boundary is measured"
    exit 1
  fi
  # The walk: at least two frames, and the first inside the guest's own mapping. A property, not a number (entry 408).
  walk_frames=$(sed -n 's/.*the guest.s walk reported \([0-9]*\) frame(s).*/\1/p' <<<"$static_out" | head -1)
  if [ -z "$walk_frames" ]; then
    echo "thunk unwind: the probe did not say how many frames the guest's walk reported, so the boundary is not measured"
    exit 1
  fi
  if [ "$walk_frames" -lt 2 ]; then
    echo "thunk unwind: the guest's walk reported $walk_frames frame(s), fewer than the guest's own frame and its caller"
    exit 1
  fi
  mapping=$(sed -n 's/.*the guest is mapped at 0x\([0-9a-f]*\) for \([0-9]*\) bytes.*/\1 \2/p' <<<"$static_out" | head -1)
  if [ -z "$mapping" ]; then
    echo "thunk unwind: the probe did not print where the guest is mapped, so the first frame cannot be checked against it"
    exit 1
  fi
  first=$(sed -n 's/.*unwind-guest: frame 0 ip 0x\([0-9a-f]*\).*/\1/p' <<<"$static_out" | head -1)
  if [ -z "$first" ]; then
    echo "thunk unwind: the walk's first frame is not frame 0 with an address, so nothing was compared"
    exit 1
  fi
  if ! awk -v ip="0x$first" -v b="0x${mapping%% *}" -v n="${mapping##* }" 'BEGIN { exit !(strtonum(ip) >= strtonum(b) && strtonum(ip) < strtonum(b) + n) }'; then
    echo "thunk unwind: the walk's first frame is outside the guest's own mapping, so the bias it walked with is not this object's"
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
  static_words="($static_count name(s) unanswered) loads and its walk reports $walk_frames frame(s) with frame 0 inside its own mapping, a throw caught inside the guest returns 42, and a throw across the boundary terminates with status 134"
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
echo "thunk unwind: frontier on glibc $glibc, measured here - the dynamically linked guest $dynamic_words; the statically linked guest $static_words"
