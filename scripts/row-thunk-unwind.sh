#!/bin/bash
# What a guest sees today when it unwinds across a boundary we inserted.
#
# A4 inserts thunks between System V and Windows calling conventions, and the hazard in the plan is a guest that unwinds
# across one. Before a thunk is written, the answer has to be measured rather than assumed. This row builds a guest whose
# exported function raises a C++ exception (fixtures/thunk/unwind-guest.cpp) and asks this tree's loader to load it, two
# ways, and prints the frontier line that says what stands in the way (docs/DECISIONS.md entry 399).
set -u
cd "$(dirname "$0")/.." || exit 1
out=target/thunk
mkdir -p "$out"
if ! command -v g++ >/dev/null 2>&1; then
  echo "thunk unwind: no g++ on PATH, so the fixture cannot be built and nothing is measured"
  exit 1
fi
if ! g++ -shared -fPIC -o "$out/unwind-guest.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the fixture did not compile"
  exit 1
fi
echo "thunk unwind: built $out/unwind-guest.so ($(stat -c %s "$out/unwind-guest.so") bytes) from fixtures/thunk/unwind-guest.cpp"
dynamic=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest.so" 2>&1)
printf '%s\n' "$dynamic" | sed 's/^/  /'
if ! grep -qF '_ZTIi@CXXABI_1.3 is undefined' <<<"$dynamic"; then
  echo "thunk unwind: the dynamically linked guest did not report the versioned libstdc++ import this row expects"
  exit 1
fi
if ! g++ -shared -fPIC -static-libstdc++ -static-libgcc -o "$out/unwind-guest-static.so" fixtures/thunk/unwind-guest.cpp; then
  echo "thunk unwind: the statically linked fixture did not compile"
  exit 1
fi
static=$(cargo run -q -p anyandroid-native --example unwind_probe -- "$out/unwind-guest-static.so" 2>&1)
printf '%s\n' "$static" | sed 's/^/  /'
if ! grep -qF 'dl_iterate_phdr@GLIBC_2.2.5 is undefined' <<<"$static"; then
  echo "thunk unwind: the statically linked guest did not report the symbol this row expects"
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
echo "thunk unwind: frontier - no guest that throws can be loaded yet: the dynamically linked one imports _ZTIi@CXXABI_1.3 from libstdc++.so.6, and the statically linked one now stops at dl_iterate_phdr@GLIBC_2.2.5, which is what its unwinder asks for to find its own frame tables; the TLS relocation and the stderr data symbol that stopped it before are fixed"
