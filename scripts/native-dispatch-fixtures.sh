#!/usr/bin/env bash
# Build the native dispatch fixture's two halves and check the checked-in DEX against the Java source.
#   scripts/native-dispatch-fixtures.sh          build into target/native-dispatch and print the digests
#   scripts/native-dispatch-fixtures.sh --check  rebuild the DEX and fail if the checked-in .hex is stale
#
# The Java side is compiled with the JDK 11 that java-11-openjdk provides and dexed with the R8 jar the boot
# DEX already uses, so no javac on PATH is needed: the compiler is reached through java -m jdk.compiler
# (docs/DECISIONS.md entry 270). The C side is one object with one exported symbol.
set -euo pipefail
cd "$(dirname "$0")/.."
R8_VERSION=8.3.37
# The same jar, the same pin and the same check the boot DEX uses (scripts/build-boot-dex.sh): this script fetches it
# itself rather than assuming some earlier script already put it in target/tools, because on a runner whose cache
# missed, nothing has (docs/DECISIONS.md entry 303).
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_URL="https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar"
R8_JAR=target/tools/r8-$R8_VERSION.jar
HEX=fixtures/native-dispatch/classes.dex.hex
CHECK=0; [ "${1:-}" = "--check" ] && CHECK=1
if [ ! -f "$R8_JAR" ]; then
  mkdir -p target/tools
  # A fetch that fails is a different fact from a stale checked-in DEX, and the message says which: the first run on a
  # cold target directory fails here, and the words have to be about the download.
  if ! command -v curl >/dev/null 2>&1; then
    echo "native dispatch: no curl on PATH and no $R8_JAR cached, so the dexer could not be fetched"
    exit 1
  fi
  if ! curl -fsSL -o "$R8_JAR.part" "$R8_URL"; then
    rm -f "$R8_JAR.part"
    echo "native dispatch: the dexer download failed: $R8_URL"
    exit 1
  fi
  mv "$R8_JAR.part" "$R8_JAR"
fi
echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null || {
  echo "native dispatch: $R8_JAR does not match its pin $R8_SHA256"
  exit 1
}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex"
java -m jdk.compiler/com.sun.tools.javac.Main -source 11 -target 11 -nowarn -d "$work/classes" \
  fixtures/native-dispatch/java/anyandroid/fixture/*.java
java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 21 --output "$work/dex" "$work"/classes/anyandroid/fixture/*.class
python3 -c "import sys;print(open(sys.argv[1],'rb').read().hex())" "$work/dex/classes.dex" > "$work/classes.dex.hex"
if [ $CHECK = 1 ]; then
  cmp -s "$work/classes.dex.hex" "$HEX" || { echo "native dispatch: $HEX is stale against the Java source"; exit 1; }
  echo "native dispatch: $HEX matches the Java source, $(wc -c < "$HEX") bytes of hex"
else
  cp "$work/classes.dex.hex" "$HEX"
  echo "native dispatch: wrote $HEX"
fi
mkdir -p target/native-dispatch
${CC:-cc} -shared -fPIC -o target/native-dispatch/libnativeprobe.so fixtures/native-dispatch/probe.c
echo "native dispatch: dex $(sha256sum "$HEX" | cut -d' ' -f1) $HEX"
echo "native dispatch: so  $(sha256sum target/native-dispatch/libnativeprobe.so | cut -d' ' -f1) target/native-dispatch/libnativeprobe.so"
