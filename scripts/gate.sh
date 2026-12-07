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
step cargo test -p anyandroid-ui --test caret --test monospace -- --nocapture
# The boot DEX ships inside the binary. A stale one is a binary that does not carry the Java that was
# just changed, and that failure shows up as a behaviour difference, not as a build error.
step bash scripts/build-boot-dex.sh --check
step cargo build -p anyandroid-cli --features render
step bash scripts/java-lib-test.sh
# The headless keyed rows, which also carry the focus line into the log. This row needs the binary the
# step above builds: a binary without the render feature dies in onCreate at setContentView with "no
# window is attached", which reads like a wall in the repository and is a build configuration
# (docs/WORKING_RULES.md, "A build configuration is part of the measurement").
step bash scripts/editor-key-delivery.sh
# The ELF loader probe: build the test object and load it. It needs a C compiler for the object, and it
# exercises crates/native end to end (docs/DECISIONS.md entry 82).
step bash scripts/native-fixture.sh
step cargo run -p anyandroid-native --example probe -- target/native-fixture/libtlsfixture.so
echo "gate: all rows passed"
