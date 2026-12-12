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
R8_JAR=$(bash scripts/fetch-r8.sh)
# The jar, its version and its pin live in one place now, and this script fetches and verifies it rather than assuming
# some earlier script already put it in target/tools, because on a runner whose cache missed, nothing has
# (docs/DECISIONS.md entries 303 and 307).
HEX=fixtures/native-dispatch/classes.dex.hex
CHECK=0; [ "${1:-}" = "--check" ] && CHECK=1
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex"
java -m jdk.compiler/com.sun.tools.javac.Main -source 11 -target 11 -nowarn -d "$work/classes" \
  fixtures/native-dispatch/java/anyandroid/fixture/*.java
java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 21 --output "$work/dex" "$work"/classes/anyandroid/fixture/*.class
python3 -c "import sys;print(open(sys.argv[1],'rb').read().hex())" "$work/dex/classes.dex" > "$work/classes.dex.hex"
if [ $CHECK = 1 ]; then
  # Through the reporter the boot DEX row uses (entry 306): decode both hex renderings, compare the DEX bytes, and say
  # where the first difference is and which header field it lands in. Comparing the hex text made this row fail on
  # Windows against a file with the same bytes (entry 317).
  if ! python3 scripts/dex-diff.py "$HEX" "$work/classes.dex.hex"; then
    echo "native dispatch: $HEX is stale against the Java source"
    exit 1
  fi
  echo "native dispatch: $HEX matches the Java source, $(wc -c < "$HEX") bytes of hex"
else
  cp "$work/classes.dex.hex" "$HEX"
  echo "native dispatch: wrote $HEX"
fi
mkdir -p target/native-dispatch
${CC:-cc} -shared -fPIC -o target/native-dispatch/libnativeprobe.so fixtures/native-dispatch/probe.c
echo "native dispatch: dex $(sha256sum "$HEX" | cut -d' ' -f1) $HEX"
echo "native dispatch: so  $(sha256sum target/native-dispatch/libnativeprobe.so | cut -d' ' -f1) target/native-dispatch/libnativeprobe.so"
