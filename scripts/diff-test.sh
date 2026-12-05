#!/usr/bin/env bash
# Differential test: compile tests/java/*.java with javac, run them on a real JVM (the oracle),
# convert to DEX with Google's d8 (R8 jar), run the DEX with `anyandroid run-dex`, compare stdout.
#   scripts/diff-test.sh                    compare only
#   scripts/diff-test.sh --update-fixtures  also refresh crates/vm/tests/fixtures/real/*.hex + *.expected
# Needs: JDK 11+ (javac), curl, python3, and a built `anyandroid` (cargo build -p anyandroid-cli).
set -euo pipefail
cd "$(dirname "$0")/.."
R8_VERSION=8.3.37
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_JAR=target/tools/r8-$R8_VERSION.jar
BIN=${ANYANDROID_BIN:-target/debug/anyandroid}
UPDATE=0; [ "${1:-}" = "--update-fixtures" ] && UPDATE=1

if [ ! -f "$R8_JAR" ]; then
  mkdir -p target/tools
  curl -fsSL -o "$R8_JAR" "https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar"
fi
echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null || { echo "r8 jar checksum mismatch"; exit 1; }

if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi
[ -x "$BIN" ] || { echo "build first: cargo build -p anyandroid-cli"; exit 1; }

work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail=0
for src in tests/java/*.java; do
  name=$(basename "$src" .java)
  mkdir -p "$work/$name"
  "${JAVAC[@]}" --release 8 -nowarn -d "$work/$name" "$src" 2>"$work/$name.javac.log" || { cat "$work/$name.javac.log"; exit 1; }
  java -cp "$work/$name" "$name" >"$work/$name.expected"
  java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 24 --output "$work/$name" $(find "$work/$name" -name '*.class') 2>"$work/$name.d8.log" || { cat "$work/$name.d8.log"; exit 1; }
  if "$BIN" run-dex "$work/$name/classes.dex" "L$name;" >"$work/$name.actual" 2>"$work/$name.err" && diff -u "$work/$name.expected" "$work/$name.actual" >"$work/$name.diff"; then
    echo "ok   $name ($(wc -l <"$work/$name.expected") lines)"
  else
    echo "FAIL $name"; head -30 "$work/$name.diff" 2>/dev/null || true; head -5 "$work/$name.err" || true; fail=1
  fi
  if [ $UPDATE = 1 ]; then
    python3 -c "import sys;print(open(sys.argv[1],'rb').read().hex())" "$work/$name/classes.dex" >"crates/vm/tests/fixtures/real/$name.dex.hex"
    cp "$work/$name.expected" "crates/vm/tests/fixtures/real/$name.expected"
  fi
done
exit $fail
