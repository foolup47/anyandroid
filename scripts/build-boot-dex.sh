#!/usr/bin/env bash
# Build the Java core library (tests/java-lib/src) into the boot DEX that ships inside the binary.
#   scripts/build-boot-dex.sh           write crates/vm/boot/classes.dex
#   scripts/build-boot-dex.sh --check   rebuild and fail if the checked-in DEX is stale (CI)
set -euo pipefail
cd "$(dirname "$0")/.."
# The Java half of the view-class table is generated from crates/ui/src/view_kinds.rs, and a
# stale copy would compile fine and put a class on one side only. Check it before compiling.
python3 scripts/gen-view-kinds.py --check
R8_VERSION=8.3.37
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_JAR=target/tools/r8-$R8_VERSION.jar
OUT=crates/vm/boot/classes.dex.hex
CHECK=0; [ "${1:-}" = "--check" ] && CHECK=1
[ -f "$R8_JAR" ] || { mkdir -p target/tools; curl -fsSL -o "$R8_JAR" "https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar"; }
echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null || { echo "r8 jar checksum mismatch"; exit 1; }
if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi
# The DEX bytes depend on the javac that made the class files (javac 15+ adds enum $values(), changes
# lambda and string-concat code, and so on). The checked-in DEX is built with JDK 11, so --check
# refuses to compare under another JDK instead of reporting a false "stale".
JDK_MAJOR=$(java -version 2>&1 | sed -n '1s/.*version "\([0-9]*\).*/\1/p')
echo "JDK major version: $JDK_MAJOR (checked-in DEX is built with 11); R8 $R8_VERSION"
if [ "$JDK_MAJOR" != "11" ]; then
  if [ $CHECK = 1 ]; then echo "error: --check needs JDK 11, found $JDK_MAJOR (CI uses actions/setup-java with Temurin 11)"; exit 1; fi
  echo "warning: building with JDK $JDK_MAJOR, the result will differ from the checked-in DEX built with JDK 11"
fi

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
  # The comparison decodes both hex renderings and compares the DEX bytes, so a difference in how the file was
  # written cannot read as a difference in the artifact; on a mismatch it says where the first difference is and
  # which header field it falls in (scripts/dex-diff.py, docs/DECISIONS.md entry 306).
  if python3 scripts/dex-diff.py "$OUT" "$work/classes.dex.hex" >"$work/dex-diff.log" 2>&1; then
    cat "$work/dex-diff.log"
    echo "boot dex is up to date ($(wc -c <"$work/dex/classes.dex") bytes, sha256 $(sha256sum "$work/dex/classes.dex" | cut -d' ' -f1))"
  else
    mkdir -p target; cp "$work/classes.dex.hex" target/boot-dex-rebuilt.hex
    cat "$work/dex-diff.log"
    echo "boot dex is STALE: run scripts/build-boot-dex.sh (rebuilt copy saved to target/boot-dex-rebuilt.hex; rebuilt $(wc -c <"$work/dex/classes.dex") bytes, checked-in $(( $(wc -c <"$OUT") / 2 )) bytes)"
    exit 1
  fi
else
  mkdir -p "$(dirname "$OUT")"
  cp "$work/classes.dex.hex" "$OUT"
  echo "wrote $OUT ($(wc -c <"$work/dex/classes.dex") bytes of dex, sha256 $(sha256sum "$work/dex/classes.dex" | cut -d' ' -f1), $(find "$work/classes" -name '*.class' | wc -l) classes)"
fi
