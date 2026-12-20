#!/bin/bash
# What a guest's dl_iterate_phdr is handed, measured against what this loader recorded.
#
# An unwinder finds an object's frame tables by asking dl_iterate_phdr for its load bias and program headers. A
# wrong bias does not fail, it unwinds in the wrong place, so the value is compared with the bias the loader
# wrote into the module's relocations before anything is built on it (docs/DECISIONS.md entry 404).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1
out=target/thunk
mkdir -p "$out"
if ! cc -shared -fPIC -o "$out/phdr-guest.so" fixtures/thunk/phdr-guest.c; then
  echo "thunk phdr: the fixture did not compile"
  exit 1
fi
echo "thunk phdr: built $out/phdr-guest.so ($(stat -c %s "$out/phdr-guest.so") bytes) from fixtures/thunk/phdr-guest.c"
walk=$(cargo run -q -p anyandroid-native --example phdr_probe -- "$out/phdr-guest.so" 2>&1)
printf '%s\n' "$walk" | sed 's/^/  /'
# The guest's own callback read the bias and the program-header count this loader recorded for it.
if ! grep -qF 'phdr-guest: this object'"'"'s bias and program-header count are the ones the loader recorded' <<<"$walk"; then
  echo "thunk phdr: the guest's callback did not read the bias and program-header count this loader recorded"
  exit 1
fi
# A callback that returns zero walks every mapped object; here there is one.
if ! grep -qF 'phdr-guest: the walk returned 0 after 1 object(s)' <<<"$walk"; then
  echo "thunk phdr: the walk did not cover exactly the one mapped object this load registered"
  exit 1
fi
# A callback that returns non-zero stops the walk and its value is the walk's value.
if ! grep -qF 'phdr-guest: the stopping walk returned 7 after 1 object(s)' <<<"$walk"; then
  echo "thunk phdr: a callback returning 7 did not stop the walk and become its return"
  exit 1
fi
# The callback takes three arguments - the struct, the size of the struct and the caller's own pointer - and the size
# is what a guest can use to tell whether the struct it is reading is the one it was compiled against. A walk that
# handed two arguments put the caller's pointer in the size slot, which read as a size of zero to anything that looked,
# and this line is what would have caught it (docs/DECISIONS.md entry 406).
if ! grep -qF 'phdr-guest: the callback was handed size 64, and the struct is 64 bytes here' <<<"$walk"; then
  echo "thunk phdr: the callback was not handed the size of the struct it was given"
  exit 1
fi
if grep -q 'SIZE MISMATCH' <<<"$walk"; then
  echo "thunk phdr: the size argument and the struct the guest reads disagree"
  exit 1
fi
# The registry holds a stand-in for libc.so.6 as well as the guest; the stand-in is not a mapped object and must
# not appear in the walk, or an unwinder would be handed an object with no bias and no program headers.
# Two numbers, because they are two questions: the registry holds the stand-in and the guest, and the walk covers the one
# that is a mapped object (docs/DECISIONS.md entry 529).
if ! grep -qF 'phdr-probe: the registry holds 2 module(s) and 1 of them have program headers' <<<"$walk"; then
  echo "thunk phdr: the registry did not hold the stand-in and the guest, or the walk did not leave the stand-in out, so this row measured something else"
  exit 1
fi
if grep -q 'MISMATCH' <<<"$walk"; then
  echo "thunk phdr: the bias or the program-header count disagreed with what the loader recorded"
  exit 1
fi
glibc=$(ldd --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+' | tail -1)
[ -n "$glibc" ] || glibc="unknown"
echo "thunk phdr on glibc $glibc: the walk covers the objects this loader mapped and nothing else, hands the recorded bias, and a callback that returns non-zero stops it"
