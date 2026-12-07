#!/usr/bin/env bash
# The crate builds for Windows, checked here rather than discovered in CI (docs/DECISIONS.md entry 98).
#
# Why this row exists: entry 97 shipped a crate that did not compile for x86_64-pc-windows-msvc. Nothing in
# the local gate compiled for that target, so the first thing to notice was the Windows job, and main went
# red. The target is checked for rather than skipped: a check that quietly skips itself is the same silence
# that cost the red main, so a missing target fails here with the one line that fixes it.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc
if ! rustup target list --installed | grep -qx "$target"; then
  echo "windows-check: the $target target is not installed, and this row does not skip itself:"
  echo "windows-check: rustup target add $target"
  exit 1
fi
echo "windows-check: rustup target list --installed has $target"
cargo check --workspace --all-targets --target "$target"
