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

# A compiler that answers --version is not a compiler that can build a guest, and a probe that compiles its own synthetic
# file is not asking the build's question either (docs/DECISIONS.md entries 933 and 936). 932's probe preprocessed an empty
# file, which on a Windows host returned --target=x86_64-unknown-linux-gnu and produced an ELF object rust-lld could link;
# 933's probe compiled a file including stdio.h, which that host cannot compile for a Linux target, so the target flags came
# back empty, the compile fell to the native target, the object was COFF, and rust-lld refused it. The question the build
# actually asks is whether this compiler can produce an ELF object from THIS source with THESE flags, so that is what is
# asked, and the answer is checked against the object's own magic rather than against the compiler's opinion.
is_elf() { [ "$(od -An -tx1 -N4 "$1" 2>/dev/null | tr -d ' \n')" = "7f454c46" ]; }

find_rust_lld() {
  local sysroot candidate
  sysroot=$(rustc --print sysroot 2>/dev/null) || return 1
  for candidate in "$sysroot"/lib/rustlib/*/bin/rust-lld "$sysroot"/lib/rustlib/*/bin/rust-lld.exe; do
    if [ -x "$candidate" ]; then printf '%s' "$candidate"; return 0; fi
  done
  command -v rust-lld 2>/dev/null
}

try_build() { # compiler, flags -> 0 when it produced an ELF object from $src
  local cc=$1
  shift
  # shellcheck disable=SC2086
  "$cc" "$@" -nostdlib -c -o "$work/probe.o" "$src" >"$work/probe.log" 2>&1 && is_elf "$work/probe.o"
}

# The flag sets, widest first: the ELF target with the position-independent flag, then each alone. A host whose native
# target is not ELF can only take the first, and a host that needs neither takes the third.
choose_build() { # -> "compiler|flags" on stdout
  local candidate flags candidates
  if [ -n "${ELF_GUEST_CC:-}" ]; then candidates=("$ELF_GUEST_CC"); else candidates=(clang cc gcc); fi
  for candidate in "${candidates[@]}"; do
    command -v "$candidate" >/dev/null 2>&1 || continue
    for flags in "--target=x86_64-unknown-linux-gnu -fPIC" "--target=x86_64-unknown-linux-gnu" "-fPIC" ""; do
      # shellcheck disable=SC2086
      if try_build "$candidate" $flags; then
        # The answer is printed, not just used: a Windows log that shows only the link failing says nothing about which
        # candidate the probe chose or what it saw, and a diagnosis that rests on the script's code rather than on the run is
        # the shape this record keeps finding (docs/DECISIONS.md entry 936).
        echo "build-elf-guest: probe: $candidate ${flags:-(native target)} built $src and the object carries the ELF magic $(od -An -tx1 -N4 "$work/probe.o" | tr -d ' \n')" >&2
        printf '%s|%s' "$candidate" "$flags"
        return 0
      fi
    done
  done
  return 1
}

work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
chosen=$(choose_build) || {
  # The compiler's own words come first: a row that reads the frontier of this message is looking for the linker's or the
  # compiler's statement, and a paragraph of mine in front of it pushed that out of the window the row reads
  # (docs/DECISIONS.md entry 936).
  sed 's/^/build-elf-guest:   /' "$work/probe.log" >&2
  echo "build-elf-guest: no candidate produced an ELF object from $src; tried $(if [ -n "${ELF_GUEST_CC:-}" ]; then printf '%s' "$ELF_GUEST_CC"; else printf 'clang cc gcc'; fi) with --target=x86_64-unknown-linux-gnu -fPIC, --target alone, -fPIC alone, and no flags, and the last attempt's words are above" >&2
  exit 1
}
cc=${chosen%%|*}
tflags=${chosen#*|}
if ! msg=$("$cc" $tflags -nostdlib -c -o "$obj" "$src" 2>&1); then
  echo "build-elf-guest: $cc ${tflags:-(native target)} could not compile $src, though its probe did:" >&2
  printf '%s\n' "$msg" >&2
  exit 1
fi
if ! is_elf "$obj"; then
  echo "build-elf-guest: $cc ${tflags:-(native target)} produced $obj and it is not an ELF object, so rust-lld cannot link it" >&2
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
