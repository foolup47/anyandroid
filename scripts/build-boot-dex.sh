#!/usr/bin/env bash
# Build the Java core library (tests/java-lib/src) into the boot DEX that ships inside the binary.
#   scripts/build-boot-dex.sh           write crates/vm/boot/classes.dex
#   scripts/build-boot-dex.sh --check   rebuild and fail if the checked-in DEX is stale (CI)
set -euo pipefail
cd "$(dirname "$0")/.."
R8_VERSION=8.3.37
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_JAR=target/tools/r8-$R8_VERSION.jar
OUT=crates/vm/boot/classes.dex.hex
CHECK=0; [ "${1:-}" = "--check" ] && CHECK=1
[ -f "$R8_JAR" ] || { mkdir -p target/tools; curl -fsSL -o "$R8_JAR" "https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar"; }
echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null || { echo "r8 jar checksum mismatch"; exit 1; }
if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi

work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex"
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/src -source 11 -target 11 -nowarn -d "$work/classes" \
  $(find tests/java-lib/src -name '*.java')
# The VM provides Throwable and friends itself: the stubs only tell d8 what they extend (--classpath), they are not dex input.
mkdir -p "$work/stubs"
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/stubs -source 11 -target 11 -nowarn -d "$work/stubs" \
  $(find tests/java-lib/stubs -name '*.java')
java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 24 --classpath "$work/stubs" --output "$work/dex" $(find "$work/classes" -name '*.class') 2>"$work/d8.log" || { cat "$work/d8.log"; exit 1; }
if [ -s "$work/d8.log" ]; then echo "d8 warnings:"; cat "$work/d8.log"; exit 1; fi

python3 -c "import binascii,sys;print(binascii.hexlify(open(sys.argv[1],'rb').read()).decode())" "$work/dex/classes.dex" >"$work/classes.dex.hex"
if [ $CHECK = 1 ]; then
  if cmp -s "$work/classes.dex.hex" "$OUT"; then
    echo "boot dex is up to date ($(wc -c <"$work/dex/classes.dex") bytes, sha256 $(sha256sum "$work/dex/classes.dex" | cut -d' ' -f1))"
  else
    echo "boot dex is STALE: run scripts/build-boot-dex.sh"
    exit 1
  fi
else
  mkdir -p "$(dirname "$OUT")"
  cp "$work/classes.dex.hex" "$OUT"
  echo "wrote $OUT ($(wc -c <"$work/dex/classes.dex") bytes of dex, sha256 $(sha256sum "$work/dex/classes.dex" | cut -d' ' -f1), $(find "$work/classes" -name '*.class' | wc -l) classes)"
fi
