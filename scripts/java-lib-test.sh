#!/usr/bin/env bash
# Build the Java core library (tests/java-lib/src) into a boot DEX and run the library tests:
# each tests/java-lib/*Test.java runs on a real JVM (the oracle) and on the interpreter with that
# boot DEX, and the outputs must match.
#   scripts/java-lib-test.sh                   compare only
#   scripts/java-lib-test.sh --update-fixtures also refresh crates/vm/tests/fixtures/lib/*.hex + *.expected
#                                              (cargo test replays them without needing a JDK)
set -euo pipefail
cd "$(dirname "$0")/.."
# The Java half of the view-class table is generated from crates/ui/src/view_kinds.rs, and a
# stale copy would compile fine and put a class on one side only. Check it before compiling.
python3 scripts/gen-view-kinds.py --check
R8_VERSION=8.3.37
R8_SHA256=59753e70a74f918389cc87f1b7d66b5c0862932559167425708ded159e3de439
R8_JAR=target/tools/r8-$R8_VERSION.jar
BIN=${ANYANDROID_BIN:-target/debug/anyandroid}
UPDATE=0; [ "${1:-}" = "--update-fixtures" ] && UPDATE=1
[ -f "$R8_JAR" ] || { mkdir -p target/tools; curl -fsSL -o "$R8_JAR" "https://dl.google.com/android/maven2/com/android/tools/r8/$R8_VERSION/r8-$R8_VERSION.jar"; }
echo "$R8_SHA256  $R8_JAR" | sha256sum -c - >/dev/null || { echo "r8 jar checksum mismatch"; exit 1; }
if command -v javac >/dev/null; then JAVAC=(javac); else JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main); fi
[ -x "$BIN" ] || { echo "build first: cargo build -p anyandroid-cli"; exit 1; }

work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/boot" "$work/bootdex"
echo "== boot DEX (java.* from tests/java-lib/src) =="
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/src -source 11 -target 11 -nowarn -d "$work/boot" \
  $(find tests/java-lib/src -name '*.java')
mkdir -p "$work/stubs"
"${JAVAC[@]}" --patch-module java.base=tests/java-lib/stubs -source 11 -target 11 -nowarn -d "$work/stubs" \
  $(find tests/java-lib/stubs -name '*.java')
java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 24 --classpath "$work/stubs" --output "$work/bootdex" $(find "$work/boot" -name '*.class') 2>"$work/boot-d8.log" || { cat "$work/boot-d8.log"; exit 1; }
if [ -s "$work/boot-d8.log" ]; then echo "d8 warnings in the boot DEX build:"; cat "$work/boot-d8.log"; exit 1; fi
echo "classes: $(find "$work/boot" -name '*.class' | wc -l), boot dex: $(wc -c <"$work/bootdex/classes.dex") bytes"

fail=0
# FileTest compares our File with a real JVM's path logic, which is only the right answer on a POSIX
# JVM: a Windows JVM would give Windows semantics. Skip it there, say why, and never skip it silently.
jvm_sep=$(java -XshowSettings:properties -version 2>&1 | sed -n 's/^ *file.separator = //p')
# An empty answer means this probe is broken, which must fail the step: it must never look like the
# expected "not POSIX" skip. Only a determined non-"/" separator may skip FileTest.
[ -n "$jvm_sep" ] || { echo "FAIL: could not read file.separator from the JVM (the probe is broken)"; exit 1; }
case "$(uname -s)" in Linux|Darwin) host_posix=1 ;; *) host_posix=0 ;; esac
if [ "$host_posix" = 1 ] && [ "$jvm_sep" != "/" ]; then echo "FAIL: a POSIX host whose JVM reports file.separator '$jvm_sep'"; exit 1; fi
# Class path separator and path form for the JVM: a Windows JVM wants ";" and native paths.
if [ "$jvm_sep" = "/" ]; then PSEP=":"; wp() { printf '%s' "$1"; }; else PSEP=";"; wp() { cygpath -w "$1" 2>/dev/null || printf '%s' "$1"; }; fi
# Line endings are normalised on BOTH sides before comparing: a Windows JVM writes CRLF and our VM
# writes LF, and a difference that is only the line ending is not a difference in what the program
# printed. CRLF and a lone CR both become LF. Nothing else is touched (docs/DECISIONS.md entry 45).
norm() { sed -e 's/\r$//' -e 's/\r/\n/g' "$1" >"$1.n" && mv "$1.n" "$1"; }
# A failing test shows at most this many lines of its diff, then a count of the rest, so one failure
# cannot bury the summary. The full diff stays in $work/<test>/diff, and with KEEP_DIFFS=<dir> it is copied there.
DIFF_LINES=${DIFF_LINES:-20}
summary=()
for src in tests/java-lib/*Test.java; do
  name=$(basename "$src" .java)
  # UriTest builds Uris from java.io.File paths, which on a Windows JVM are Windows paths, so it
  # needs the same POSIX JVM as FileTest.
  if { [ "$name" = FileTest ] || [ "$name" = UriTest ]; } && [ "$jvm_sep" != "/" ]; then
    reason="this JVM's file.separator is '$jvm_sep', not '/', so it is not an oracle for POSIX paths"
    echo "skip $name: $reason"
    summary+=("skip $name: $reason")
    continue
  fi
  mkdir -p "$work/$name/app" "$work/$name/dex"
  # the boot classes on the class path give a test the android.* classes it uses (the JDK ignores the java.* ones)
  if ! "${JAVAC[@]}" -nowarn -cp "$(wp "$work/boot")" -d "$work/$name/app" "$src" >"$work/$name/javac.log" 2>&1; then
    echo "FAIL $name (javac)"; head -20 "$work/$name/javac.log"; summary+=("FAIL $name: javac failed"); fail=1; continue
  fi
  # -Duser.dir=/ : our File resolves a relative path against "/", as Android does
  jvm_status=0
  java -Duser.dir=/ -cp "$(wp "$work/$name/app")${PSEP}$(wp "$work/boot")" "$name" >"$work/$name/expected" 2>&1 || jvm_status=$?
  if [ $jvm_status != 0 ]; then
    echo "FAIL $name (the JVM run exited $jvm_status)"; head -20 "$work/$name/expected"; summary+=("FAIL $name: the JVM run exited $jvm_status"); fail=1; continue
  fi
  if ! java -cp "$R8_JAR" com.android.tools.r8.D8 --min-api 24 --lib "$work/boot" --output "$work/$name/dex" \
      $(find "$work/$name/app" -name '*.class') 2>"$work/$name/d8.log"; then
    cat "$work/$name/d8.log"; summary+=("FAIL $name: d8 failed"); fail=1; continue
  fi
  vm_status=0
  "$BIN" run-dex --boot "$work/bootdex/classes.dex" "$work/$name/dex/classes.dex" "L$name;" \
    >"$work/$name/actual" 2>"$work/$name/err" || vm_status=$?
  norm "$work/$name/expected"; norm "$work/$name/actual"
  # The diff is computed first and the exit status is read after it: with `[ $vm_status = 0 ] && diff`
  # a VM that crashed left no diff file, and the failure was then reported as
  # "line 93: .../diff: No such file or directory" instead of as the failure it was. A check that
  # cannot report is worse than a missing check, because it looks like one (docs/DECISIONS.md
  # entry 58).
  diff -u "$work/$name/expected" "$work/$name/actual" >"$work/$name/diff" || true
  if [ $vm_status = 0 ] && [ ! -s "$work/$name/diff" ]; then
    n=$(wc -l <"$work/$name/expected" | tr -d ' ')
    echo "ok   $name ($n lines)"
    summary+=("ok   $name ($n lines)")
    if [ $UPDATE = 1 ]; then
      mkdir -p crates/vm/tests/fixtures/lib
      python3 -c "import sys;print(open(sys.argv[1],'rb').read().hex())" "$work/$name/dex/classes.dex" >"crates/vm/tests/fixtures/lib/$name.dex.hex"
      cp "$work/$name/expected" "crates/vm/tests/fixtures/lib/$name.expected"
    fi
  elif [ $vm_status != 0 ]; then
    # The VM itself stopped. Say so, and show what it printed, before the diff: a diff against a
    # crashed run says nothing about the cause.
    echo "FAIL $name (the VM run exited $vm_status; what it printed is below)"
    head -n "$DIFF_LINES" "$work/$name/err" 2>/dev/null || true
    head -n "$DIFF_LINES" "$work/$name/actual" 2>/dev/null || true
    summary+=("FAIL $name: the VM run exited $vm_status")
    fail=1
  else
    total=$(wc -l <"$work/$name/diff" | tr -d ' ')
    echo "FAIL $name (vm exit $vm_status, diff $total lines, first $DIFF_LINES shown)"
    head -n "$DIFF_LINES" "$work/$name/diff"
    [ "$total" -le "$DIFF_LINES" ] || echo "... $((total - DIFF_LINES)) more diff lines"
    head -10 "$work/$name/err" 2>/dev/null || true
    if [ -n "${KEEP_DIFFS:-}" ]; then mkdir -p "$KEEP_DIFFS"; cp "$work/$name/diff" "$KEEP_DIFFS/$name.diff"; fi
    summary+=("FAIL $name: vm exit $vm_status, diff $total lines")
    fail=1
  fi
done
if [ "$host_posix" = 1 ] && ! { [ -s "$work/FileTest/expected" ] && [ -s "$work/UriTest/expected" ]; }; then
  echo "FAIL: FileTest or UriTest did not run on a POSIX host"; summary+=("FAIL: FileTest or UriTest did not run on a POSIX host"); fail=1
fi
# The whole result in one block at the end, so the tail of the log is enough to read it.
echo "==================== java library tests: summary ===================="
printf '%s\n' "${summary[@]}"
echo "result: $([ $fail = 0 ] && echo PASS || echo FAIL) ($(printf '%s\n' "${summary[@]}" | grep -c '^ok') ok, $(printf '%s\n' "${summary[@]}" | grep -c '^FAIL') FAIL, $(printf '%s\n' "${summary[@]}" | grep -c '^skip') skip)"
echo "====================================================================="
exit $fail
