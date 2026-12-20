#!/usr/bin/env bash
# The workspace's examples type-check for Windows with warnings as errors, and the row makes sure the target is there
# before it asks (docs/DECISIONS.md entry 482).
#
# Why a script: this row is `cargo clippy --target x86_64-pc-windows-msvc`, and the target used to be installed by a row
# that runs later, so a chunk that ran this one alone on a clean host failed for a setup reason rather than for a warning.
# `cargo check` exits 0 with a dead-code warning, which is how the unix-only helper made the Windows tip red
# (docs/DECISIONS.md entry 436), so this row stays clippy with -D warnings.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
. scripts/windows-target.sh
ensure_windows_target "windows clippy" || exit 1
cargo clippy -q -p anyandroid-native --examples --target x86_64-pc-windows-msvc -- -D warnings
echo "windows clippy: the native examples type-check for x86_64-pc-windows-msvc with warnings as errors"
