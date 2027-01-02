#!/bin/bash
# Build an ELF guest on the host that will load it, in one place.
#
# Two rows need this and both learned the same lesson the hard way: on Windows clang drives mingw's ld, which emits only
# PE, so the object has to be compiled for an ELF target and then linked by a linker that can emit ELF - rust-lld, which
# ships inside the Rust toolchain (docs/DECISIONS.md entries 423 and 429). A host that needs --target needs it here, not
# in each row, so a fix lands in one place.
#
# usage: scripts/build-elf-guest.sh <source.c> <object.o> <shared.so>
# On success prints one line naming the compiler and the linker. On failure prints their own messages and exits 1.
set -euo pipefail
src=$1
obj=$2
dest=$3

# A compiler that answers --version is not a compiler that can build a guest: it has to reach the headers the guest includes,
# and on this host clang has none while cc has them. So each candidate is asked to compile a file that includes the guests'
# headers, with the flags it will actually be given, and the first one that can is chosen (docs/DECISIONS.md entry 933).
probe_compiler() { # compiler
  local cc=$1 flags
  flags=$(target_flags "$cc")
  # shellcheck disable=SC2086
  printf '#include <stdio.h>\n#include <stdarg.h>\nint main(void){return 0;}\n' |
    "$cc" $flags -x c -fsyntax-only - >/dev/null 2>&1
}

pick_compiler() {
  if [ -n "${ELF_GUEST_CC:-}" ]; then printf '%s' "$ELF_GUEST_CC"; return 0; fi
  local candidate
  for candidate in clang cc gcc; do
    if command -v "$candidate" >/dev/null 2>&1 && probe_compiler "$candidate"; then printf '%s' "$candidate"; return 0; fi
  done
  if command -v cc >/dev/null 2>&1; then printf 'cc'; return 0; fi
  return 1
}

find_rust_lld() {
  local sysroot candidate
  sysroot=$(rustc --print sysroot 2>/dev/null) || return 1
  for candidate in "$sysroot"/lib/rustlib/*/bin/rust-lld "$sysroot"/lib/rustlib/*/bin/rust-lld.exe; do
    if [ -x "$candidate" ]; then printf '%s' "$candidate"; return 0; fi
  done
  command -v rust-lld 2>/dev/null
}

target_flags() {
  # The probe compiles a file that includes a header rather than preprocessing an empty one: a toolchain that accepts the
  # flag without that target's libc headers passed the old probe and then could not compile anything that includes one,
  # which is what made three thunk rows red on a host whose cross g++ has no headers. The headers it asks for are the ones
  # the guests include, stdarg.h first among them (docs/DECISIONS.md entry 933).
  if printf '#include <stdio.h>\n#include <stdarg.h>\nint main(void){return 0;}\n' |
       "$1" --target=x86_64-unknown-linux-gnu -x c -fsyntax-only - >/dev/null 2>&1; then
    printf '%s' "--target=x86_64-unknown-linux-gnu"
  fi
}

cc=$(pick_compiler) || { echo "build-elf-guest: no compiler on this host: neither clang nor cc is on PATH" >&2; exit 1; }
tflags=$(target_flags "$cc")
if ! msg=$("$cc" $tflags -nostdlib -fPIC -c -o "$obj" "$src" 2>&1); then
  echo "build-elf-guest: $cc ${tflags:-(native target)} could not compile $src:" >&2
  printf '%s\n' "$msg" >&2
  exit 1
fi
if lld=$(find_rust_lld); then
  if msg=$("$lld" -flavor gnu -m elf_x86_64 -shared -o "$dest" "$obj" 2>&1); then
    echo "build-elf-guest: $cc ${tflags:-(native target)} compiled $src and $lld linked $dest"
    exit 0
  fi
  echo "build-elf-guest: rust-lld could not link $obj:" >&2
  printf '%s\n' "$msg" >&2
else
  echo "build-elf-guest: rust-lld is not in the Rust toolchain on this host" >&2
fi
if msg=$("$cc" $tflags -nostdlib -fuse-ld=lld -shared -o "$dest" "$obj" 2>&1); then
  echo "build-elf-guest: $cc ${tflags:-(native target)} compiled and linked $dest with -fuse-ld=lld"
  exit 0
fi
echo "build-elf-guest: $cc -fuse-ld=lld could not link $obj:" >&2
printf '%s\n' "$msg" >&2
if msg=$("$cc" $tflags -nostdlib -shared -o "$dest" "$obj" 2>&1); then
  echo "build-elf-guest: $cc ${tflags:-(native target)} compiled and linked $dest with its default linker"
  exit 0
fi
echo "build-elf-guest: $cc's default linker could not link $obj:" >&2
printf '%s\n' "$msg" >&2
exit 1
