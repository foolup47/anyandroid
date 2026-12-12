#!/usr/bin/env bash
# Compile tests/concurrency/*.java against the boot classes and store the app DEX as a hex fixture
# (crates/vm/tests/fixtures/concurrency/classes.dex.hex) that `cargo test` runs without a JDK.
set -euo pipefail
cd "$(dirname "$0")/.."
# The jar is fetched and verified here rather than assumed: a row that leans on an earlier one fails on a cold
# runner, which is the only runner CI gives us (docs/DECISIONS.md entry 307).
R8_JAR=$(bash scripts/fetch-r8.sh)
if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/boot" "$work/app" "$work/dex"
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/src -source 11 -target 11 -nowarn -d "$work/boot" $(find tests/java-lib/src -name '*.java') 2>/dev/null
"${JAVAC[@]}" -nowarn -cp "$work/boot" -d "$work/app" tests/concurrency/*.java
java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 24 --lib "$work/boot" --output "$work/dex" $(find "$work/app" -name '*.class')
mkdir -p crates/vm/tests/fixtures/concurrency
python3 -c "import sys;print(open(sys.argv[1],'rb').read().hex())" "$work/dex/classes.dex" >crates/vm/tests/fixtures/concurrency/classes.dex.hex
echo "wrote crates/vm/tests/fixtures/concurrency/classes.dex.hex"
