#!/usr/bin/env bash
# Build the shim as a PE DLL, and print its path.
#
# Why a cdylib and not the Linux route: on Linux the crate is a staticlib and this tree links it into a shared object with
# `-Wl,--version-script=crates/shim/c/libc.map`, because bionic's `LIBC` node and the C aliases that carry it are ELF
# features. A PE image has no version nodes and no PLT, so on Windows the node is dropped deliberately and the names the
# ELF aliases forward with `jmp name@PLT` are bound by the loader against host modules instead - the DLL carries only the
# names the crate implements (docs/DECISIONS.md entry 510).
#
# The Linux artefact is untouched by this: the crate keeps `staticlib` as its declared type, and `--crate-type cdylib` on
# the command line is a per-invocation override, so no Linux build changes shape because this script exists.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
target=${SHIM_DLL_TARGET:-x86_64-pc-windows-msvc}
guest=${SHIM_GUEST:-luanti}
export SHIM_GUEST="$guest"
# `--` before `--crate-type`: cargo rustc passes only what follows it to rustc, and without the separator cargo reads
# --crate-type as its own flag and refuses (docs/DECISIONS.md entry 511).
cargo rustc -q -p anyandroid-shim --target "$target" -- --crate-type cdylib
dll=target/$target/debug/anyandroid_shim.dll
[ -f "$dll" ] || {
  echo "build-shim-dll: cargo produced no $dll for $target" >&2
  exit 1
}
echo "$dll"
