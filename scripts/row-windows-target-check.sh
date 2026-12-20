#!/usr/bin/env bash
# Every target in the workspace compiles for Windows, from a host that can install the Windows target (entry 339).
#
# This is `cargo check`, so it does not link: a C symbol declared without a cfg passes here and fails at link on the
# Windows runner, which is exactly how the tip went red on 2026-12-13. What this row does catch is the other half of
# that class - Rust that does not compile for Windows at all - and the declaration audit beside it catches the C
# symbol. Neither replaces the Windows job's own build, and the entry says so.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

target=x86_64-pc-windows-msvc
installed=$(rustup target list --installed 2>/dev/null || true)
if ! grep -qx "$target" <<< "$installed"; then
  echo "windows target check: $target is not installed here, installing it"
  if ! rustup target add "$target" 2>&1 | tail -2; then
    echo "windows target check: could not install $target, so nothing was checked"
    exit 1
  fi
fi

set +e
out=$(cargo check --all-targets --target "$target" 2>&1)
rc=$?
set -e
[ "$rc" = 0 ] || { echo "$out" | tail -30; echo "windows target check: the workspace does not compile for $target"; exit 1; }

echo "windows target check: every target in the workspace compiles for $target (check only; the link is the Windows job's)"
