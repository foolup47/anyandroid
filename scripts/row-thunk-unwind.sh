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
# The symbol a load failure stopped at, read out of the loader's own message rather than assumed.
stopped_at() {
  sed -n 's/.*symbol: \([^ ]*\) is undefined.*/\1/p' <<<"$1" | head -1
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
dynamic_stop=$(stopped_at "$dynamic")
if [ -z "$dynamic_stop" ]; then
  echo "thunk unwind: the dynamically linked guest did not load and its message named no symbol, so nothing was measured"
  exit 1
fi
if is_fixed "$dynamic_stop"; then
  echo "thunk unwind: the dynamically linked guest stopped at $dynamic_stop, which this tree has already answered: that is a regression, not a frontier"
  exit 1
fi
if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/unwind-guest-static.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the statically linked fixture did not compile"
  exit 1
fi
static=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest-static.so" 2>&1)
printf '%s\n' "$static" | sed 's/^/  /'
if ! grep -qF 'the guest did not load' <<<"$static"; then
  echo "thunk unwind: the statically linked guest loaded, so this row is measuring a different question than it records"
  exit 1
fi
static_stop=$(stopped_at "$static")
if [ -z "$static_stop" ]; then
  echo "thunk unwind: the statically linked guest did not load and its message named no symbol, so nothing was measured"
  exit 1
fi
if is_fixed "$static_stop"; then
  echo "thunk unwind: the statically linked guest stopped at $static_stop, which this tree has already answered: that is a regression, not a frontier"
  exit 1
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
echo "thunk unwind: frontier on glibc $glibc - no guest that throws can be loaded yet: the dynamically linked one stops at $dynamic_stop, the statically linked one stops at $static_stop, and neither is a symbol this tree has already answered (${fixed[*]}); what stopped them before - the stderr data symbol, the TLS relocation and dl_iterate_phdr - is fixed"
