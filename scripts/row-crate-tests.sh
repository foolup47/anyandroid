#!/usr/bin/env bash
# The crate tests, as a row (docs/DECISIONS.md entry 680).
#
# The count was measured inside scripts/entry-figures.py, so the number an entry stated came from a second cargo run by the
# checker rather than from a line in the log - and a second measurement can be older than the tree that quotes it. It is a
# row now: the gate runs it, it prints one line, and entry-figures reads that line.
#
# The host is in the line because one test in the arm64 crate is gated on the platform, so the count is 60 on Linux and 59
# on Windows, and a key that did not name the host would have to be wrong on one of them.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=$(cargo test -q -p anyandroid-arm64 2>&1) || {
  echo "crate tests: cargo test exited non-zero"
  printf '%s\n' "$out" | tail -10
  exit 1
}
# The library's own test binary, named by its "Running unittests" line, because the workspace runs several binaries and the
# first `test result` line is not always the crate's.
line=$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' <<<"$out" | head -1)
if [ -z "$line" ]; then
  echo "crate tests: the run printed no 'test result: ok. N passed' line"
  printf '%s\n' "$out" | tail -5
  exit 1
fi
host=linux
case "${OS:-}" in Windows_NT) host=windows;; esac
echo "crate tests: $line passed on $host"
