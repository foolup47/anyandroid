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

pick_compiler() {
  if [ -n "${ELF_GUEST_CC:-}" ]; then printf '%s' "$ELF_GUEST_CC"; return 0; fi
  if command -v clang >/dev/null 2>&1; then printf 'clang'; return 0; fi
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
  if "$1" --target=x86_64-unknown-linux-gnu -E -x c /dev/null >/dev/null 2>&1; then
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
