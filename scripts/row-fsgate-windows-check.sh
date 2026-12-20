#!/usr/bin/env bash
# spike/fsgate compiles for Windows, and the row makes sure the target is there before it asks (docs/DECISIONS.md entry
# 482).
#
# Why this is a script and not a bare `cargo check`: the row sits at 17 and the target used to be installed by a script
# that runs at 78, so a chunk that ran the first twenty-five rows alone on a clean host failed here with "can't find crate
# for core". The gate is chunked and a chunk has to be runnable on its own, so a row may not depend on a side effect of a
# later row. The row now ensures the target itself, idempotently and the way scripts/row-windows-target-check.sh does, and
# prints which path it took, so a reader can see whether the install happened inside this row.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

. scripts/windows-target.sh
target=x86_64-pc-windows-msvc
ensure_windows_target "fsgate windows check" || exit 1

set +e
out=$(cargo check --manifest-path spike/fsgate/Cargo.toml --target "$target" 2>&1)
rc=$?
set -e
if [ "$rc" != 0 ]; then
  printf '%s\n' "$out" | tail -30
  echo "fsgate windows check: spike/fsgate does not compile for $target"
  exit 1
fi
echo "fsgate windows check: spike/fsgate compiles for $target (check only; the link is the Windows job's)"
