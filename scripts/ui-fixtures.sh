#!/usr/bin/env bash
# Compile tests/ui-activity/*.java against the boot classes and store the app DEX as a hex fixture
# (crates/ui/tests/fixtures/ui-activity/classes.dex.hex) that `cargo test` runs without a JDK.
set -euo pipefail
cd "$(dirname "$0")/.."
R8_VERSION=8.3.37
R8_JAR=target/tools/r8-$R8_VERSION.jar
[ -f "$R8_JAR" ] || bash scripts/build-boot-dex.sh >/dev/null
if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/boot" "$work/app" "$work/dex"
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/src -source 11 -target 11 -nowarn -d "$work/boot" $(find tests/java-lib/src -name '*.java') 2>/dev/null
"${JAVAC[@]}" -nowarn -cp "$work/boot" -d "$work/app" tests/ui-activity/*.java
java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 24 --lib "$work/boot" --output "$work/dex" $(find "$work/app" -name '*.class')
mkdir -p crates/ui/tests/fixtures/ui-activity
python3 -c "import sys;print(open(sys.argv[1],'rb').read().hex())" "$work/dex/classes.dex" >crates/ui/tests/fixtures/ui-activity/classes.dex.hex
echo "wrote crates/ui/tests/fixtures/ui-activity/classes.dex.hex"
