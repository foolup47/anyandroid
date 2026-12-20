#!/usr/bin/env bash
# A host where nm fails must fail the build, not be read as a host that answers nothing. Without this, every name the
# host does provide would be classified as trapped and the link would still succeed: the plausible wrong value in the
# one place it would be hardest to see later (docs/DECISIONS.md entry 279).
#
# There are two nm calls and they are checked separately, because either one alone would leave the other silent:
#   - the crate's build script (crates/shim/build.rs), which computes the trap set;
#   - the version generator inside scripts/build-shim.sh, which decides the alias list.
# A reader has to see both tested, so this row runs each one on its own and prints a line per assertion.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim nm status" "puts a shell script called nm first on PATH, which is a POSIX mechanism, and the build script's host-library census names Linux paths"
cd "$(dirname "$0")/.."

d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
printf '#!/bin/sh\necho "nm: cannot read the symbol table" >&2\nexit 1\n' > "$d/nm"
chmod +x "$d/nm"

cargo_bin=$(PATH="$HOME/.cargo/bin:$PATH" command -v cargo)
[ -n "$cargo_bin" ] || { echo "shim nm status: cargo not found"; exit 1; }
cargo_dir=$(dirname "$cargo_bin")

# 1. The crate's build script. Run cargo directly, so the result is the build script's and not the wrapper's.
set +e
out=$(PATH="$d:$cargo_dir:$PATH" "$cargo_bin" build -q -p anyandroid-shim 2>&1)
rc=$?
set -e
if [ "$rc" = 0 ]; then
  echo "shim nm status: cargo built the crate with an nm that fails, so a host that answers nothing cannot be told from one that could not be read"
  exit 1
fi
grep -q "nm -D --defined-only" <<< "$out" || {
  echo "shim nm status: the build script failed but did not name the nm command"; printf '%s\n' "$out" | tail -3; exit 1; }
grep -q "cannot read the symbol table" <<< "$out" || {
  echo "shim nm status: the build script failed but did not carry nm's stderr"; printf '%s\n' "$out" | tail -3; exit 1; }
echo "shim nm status: the build script fails naming the nm command and its stderr, exit $rc"

# 2. The version generator. It is its own file, so it is run on its own: through build-shim.sh the crate's build
# script fails first and the generator's check would never be reached, which would make this half of the row pass
# without testing anything.
set +e
out=$(PATH="$d:$PATH" python3 scripts/shim-versions.py 2>&1)
rc=$?
set -e
if [ "$rc" = 0 ]; then
  echo "shim nm status: the generator succeeded with an nm that fails, so its alias list is unchecked"
  exit 1
fi
grep -q "build-shim: nm -D --defined-only" <<< "$out" || {
  echo "shim nm status: the generator failed but did not name its nm command"; printf '%s\n' "$out" | tail -3; exit 1; }
grep -q "cannot read the symbol table" <<< "$out" || {
  echo "shim nm status: the generator failed but did not carry nm's stderr"; printf '%s\n' "$out" | tail -3; exit 1; }
echo "shim nm status: the version generator fails naming its nm command and stderr, exit $rc"
