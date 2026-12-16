#!/usr/bin/env bash
# Make sure the Windows target is installed, idempotently, and say which path was taken (docs/DECISIONS.md entry 482).
#
# Sourced by every row that compiles for x86_64-pc-windows-msvc. The gate is chunked and a chunk has to be runnable on its
# own, so no row may depend on the target being installed by a row that runs later: before this, a chunk that ran the
# first twenty-five rows alone on a clean host failed at the fsgate check with "can't find crate for core", and the
# windows-build row refused outright with "this row does not skip itself". Both were a green that depended on state
# another row had set up.
#
#   . scripts/windows-target.sh
#   ensure_windows_target "<the row's name>" || exit 1
set -euo pipefail

ensure_windows_target() {
  local who=$1 target=x86_64-pc-windows-msvc installed
  installed=$(rustup target list --installed 2>/dev/null || true)
  if grep -qx "$target" <<<"$installed"; then
    echo "$who: $target was already installed on this host, so this row installed nothing"
    return 0
  fi
  echo "$who: $target was not installed on this host, so this row is installing it"
  if ! rustup target add "$target" 2>&1 | tail -2; then
    echo "$who: could not install $target, so nothing was compiled for Windows here"
    return 1
  fi
  # rustup's exit status is not the fact. A rustup that exits 0 and installs nothing would have this row print that it
  # installed the target and go on, and the sentence would be wrong even though the cargo call after it fails. The list is
  # the fact, so it is read again (docs/DECISIONS.md entry 483).
  installed=$(rustup target list --installed 2>/dev/null || true)
  if ! grep -qx "$target" <<<"$installed"; then
    echo "$who: rustup target add exited 0 but $target is still not in rustup target list --installed, so nothing was compiled for Windows here"
    return 1
  fi
  echo "$who: installed $target, and the check below runs against it"
  return 0
}
