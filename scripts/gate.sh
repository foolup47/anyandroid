#!/usr/bin/env bash
# The local gate: the blocking checks the Linux job runs, in the order it runs them, so a bundle is
# checked before it is sent instead of after CI finds it.
#   scripts/gate.sh
#
# Why a script and not a list in somebody's head: AJ changed tests/java-lib/src/android/view/
# ViewHost.java, the builder's own list of checks did not include the boot DEX check, and run #72
# failed on it while every row that was run came back green (docs/DECISIONS.md entry 75). A check
# that lives only in CI is a check the person cutting the bundle forgets.
set -euo pipefail
cd "$(dirname "$0")/.."
step() { echo "==== $*"; "$@"; }
step cargo fmt --all -- --check
step cargo clippy --all-targets -- -D warnings
step cargo clippy -p anyandroid-cli --features render --all-targets -- -D warnings
step cargo test --all
step cargo test -p anyandroid-ui --test font_probe -- --nocapture
# The boot DEX ships inside the binary. A stale one is a binary that does not carry the Java that was
# just changed, and that failure shows up as a behaviour difference, not as a build error.
step bash scripts/build-boot-dex.sh --check
step cargo build -p anyandroid-cli --features render
step bash scripts/java-lib-test.sh
echo "gate: all rows passed"
