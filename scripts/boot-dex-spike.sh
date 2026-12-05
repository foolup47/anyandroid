#!/usr/bin/env bash
# Spike: can javac and d8 build a DEX that defines boot classes (java.* and android.*), and can the
# VM run a program against them? Two cases:
#   1. java.util.ArrayList  - needs javac --patch-module; d8 must accept the class file it produces.
#   2. android.app.Activity - the app subclass overrides onCreate/onStart and calls super.
# Each case runs on a real JVM (the oracle) and on `anyandroid run-dex`, then diffs.
# Needs: JDK 11+, curl, and a built `anyandroid` (cargo build -p anyandroid-cli).
set -euo pipefail
cd "$(dirname "$0")/.."
R8_VERSION=8.3.37
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_JAR=target/tools/r8-$R8_VERSION.jar
BIN=${ANYANDROID_BIN:-target/debug/anyandroid}
[ -f "$R8_JAR" ] || { mkdir -p target/tools; curl -fsSL -o "$R8_JAR" "https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar"; }
echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null || { echo "r8 jar checksum mismatch"; exit 1; }
if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi
[ -x "$BIN" ] || { echo "build first: cargo build -p anyandroid-cli"; exit 1; }

work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail=0

dex_of() { # dir -> writes $1/dex/{boot,app}/classes.dex from $1/boot and $1/app
  mkdir -p "$1/dex/boot" "$1/dex/app"
  java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 21 --output "$1/dex/boot" $(find "$1/boot" -name '*.class')
  java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 21 --output "$1/dex/app" $(find "$1/app" -name '*.class')
}

# ---- case 1: java.util.ArrayList (boot) + Spike (app) --------------------------------------------
c="$work/lib"; mkdir -p "$c/boot" "$c/app"
echo "== javac without --patch-module (expected to fail) =="
if "${JAVAC[@]}" -d "$c/plain" tests/java-lib/src/java/util/ArrayList.java 2>"$c/plain.err"; then
  echo "UNEXPECTED: plain javac compiled a java.* class"; fail=1
else
  head -2 "$c/plain.err"
fi
echo "== javac --patch-module java.base =="
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/src -source 11 -target 11 -nowarn -d "$c/boot" tests/java-lib/src/java/util/ArrayList.java
"${JAVAC[@]}" -nowarn -d "$c/app" -cp "$c/boot" tests/java-lib/Spike.java
echo "class file version: $(od -An -tu1 -j6 -N2 "$c/boot/java/util/ArrayList.class" | tr -s ' ')"
echo "== d8 (class file 55) =="
dex_of "$c"
echo "== JVM vs VM =="
java -cp "$c/boot:$c/app" Spike >"$c/expected" 2>&1
"$BIN" run-dex --boot "$c/dex/boot/classes.dex" "$c/dex/app/classes.dex" 'LSpike;' >"$c/actual" 2>"$c/err" || { cat "$c/err"; fail=1; }
if diff -u <(grep -v '^BOXCACHE' "$c/expected") <(grep -v '^BOXCACHE' "$c/actual"); then
  echo "ok   java.util.ArrayList: $(grep -vc '^BOXCACHE' "$c/expected") lines identical"
else
  echo "FAIL java.util.ArrayList"; fail=1
fi
echo "info box cache: JVM $(grep '^BOXCACHE' "$c/expected" | cut -d' ' -f2) / ours $(grep '^BOXCACHE' "$c/actual" | cut -d' ' -f2) (expected difference, see docs/LIBRARY_PLAN.md)"

# ---- case 2: android.app.Activity (boot) + app subclass -----------------------------------------
c="$work/shim"; mkdir -p "$c/boot" "$c/app"
echo "== android.app.Activity subclassed by the app =="
"${JAVAC[@]}" -nowarn -d "$c/boot" tests/java-lib/shim/android/app/Activity.java tests/java-lib/shim/android/os/Bundle.java
"${JAVAC[@]}" -nowarn -d "$c/app" -cp "$c/boot" tests/java-lib/shim/Main.java
dex_of "$c"
java -cp "$c/boot:$c/app" Shim >"$c/expected" 2>&1
"$BIN" run-dex --boot "$c/dex/boot/classes.dex" "$c/dex/app/classes.dex" 'LShim;' >"$c/actual" 2>"$c/err" || { cat "$c/err"; fail=1; }
if diff -u "$c/expected" "$c/actual"; then
  echo "ok   android.app.Activity: $(wc -l <"$c/expected") lines identical (super call + override dispatch)"
else
  echo "FAIL android.app.Activity"; fail=1
fi
exit $fail
