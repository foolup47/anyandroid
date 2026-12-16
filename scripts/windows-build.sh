#!/usr/bin/env bash
# The crate is built for Windows here, not just type-checked (docs/DECISIONS.md entry 100).
#
# Why this row exists, and why it builds rather than checks: entry 98 put a "does it build on Windows" row in
# the gate, and that row ran `cargo check`, which never assembles. The stub macro emitted `.type` and `.size`,
# ELF-only assembler directives, and the msvc assembler rejected both, so ci #91 failed on a crate this row had
# called green. A check cannot see an assembler error, so this row builds the library, which does assemble it.
#
# What it proves: the whole workspace type-checks for that target, and the stub macro assembles into a COFF
# object with its three symbols defined. What it does not prove: that the workspace links for Windows, which
# needs a Windows linker and cannot happen on this host, and that a global_asm! in an example, a test or a
# binary assembles, because only the library is built here: those are type-checked above and never assembled,
# so that class still reaches CI first.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc
# The row still does not skip itself: it installs the target when it is missing and fails if the install fails, so a chunk
# run alone on a clean host reaches the same answer instead of refusing (docs/DECISIONS.md entry 482).
. scripts/windows-target.sh
ensure_windows_target "windows-build" || exit 1
echo "windows-build: rustup target list --installed has $target"
echo "windows-build: cargo check --workspace --all-targets --target $target: type errors on every target, and this does not assemble"
cargo check --workspace --all-targets --target "$target"
echo "windows-build: cargo build -p anyandroid-native --lib --target $target: this assembles the stub macro, and it cannot link on this host"
cargo build -p anyandroid-native --lib --target "$target"
rlib=target/$target/debug/libanyandroid_native.rlib
. scripts/llvm-tool.sh
# A missing llvm-nm is not a setup stop here, because this row has a weaker path that reads the object's bytes: the
# `|| exit 1` this line used to carry made the branch below unreachable, so the fallback read as resilience that was
# not there (docs/DECISIONS.md entry 405). `llvm_tool` still prints its setup line on stderr, so a reader sees why the
# weaker path was taken.
nm_tool=$(llvm_tool llvm-nm) || nm_tool=""
if [ -z "$nm_tool" ]; then
  # No symbol-table reader here, so the names are looked for in the object's own bytes rather than in its
  # symbol table: weaker evidence, and the row says which one it is giving.
  echo "windows-build: no llvm-nm here, so the COFF symbol table was not read; the names are in the object's bytes:"
  for sym in __shim_variadic_snprintf __shim_variadic_printf __shim_variadic_android_log_print; do
    if ! grep -qa "$sym" "$rlib"; then
      echo "windows-build: $sym is not in $rlib"
      exit 1
    fi
    echo "windows-build: $sym is in $rlib"
  done
  exit 0
fi
echo "windows-build: the stub symbols in the COFF object:"
for sym in __shim_variadic_snprintf __shim_variadic_printf __shim_variadic_android_log_print; do
  line=$("$nm_tool" --defined-only --extern-only "$rlib" | grep -w "$sym" | head -1)
  if [ -z "$line" ]; then
    echo "windows-build: $sym is not a defined external symbol in $rlib"
    exit 1
  fi
  echo "windows-build: $line"
done
