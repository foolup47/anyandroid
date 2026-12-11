#!/usr/bin/env bash
# JNI reference lifetime on the ARM64 path: the fixture asserts the answers this runner defines for a live
# reference, a deleted one and a wrong-kind one (docs/DECISIONS.md entry 235).
#
# It is not a gate row: linking a shared object needs a zig toolchain, which the gate does not fetch, so the row
# runs where ZIG names one, exactly as the B3 linked fixture does.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=target/arm64-jniref
mkdir -p "$work"

zig=${ZIG:-}
if [ -z "$zig" ]; then zig=$(command -v zig || true); fi
if [ -z "$zig" ] || [ ! -x "$zig" ]; then
  echo "jniref: no zig to link a shared object with; set ZIG to a zig binary"
  exit 1
fi
echo "jniref: zig $("$zig" version) at $zig"

"$zig" cc -target aarch64-linux-gnu -shared -nostdlib -o "$work/cases.so" fixtures/arm64/jniref/cases.s
echo "jniref: fixture $(sha256sum "$work/cases.so" | cut -d' ' -f1), $(wc -c < "$work/cases.so") bytes, $(readelf -h "$work/cases.so" | awk '/Type:/ {print $2, $3, $4}')"

cargo build -q -p anyandroid-loader --example elfrun

at() { readelf -sW "$work/cases.so" | awk -v n="$1" '$8 == n { print "0x"$2; exit }'; }

# check <case> <expected exit> <a line the run must print> <a value x0 must hold, or ->
check() {
  local case=$1 want=$2 line=$3 value=$4
  local entry out rc
  entry=$(at "case_jni_$case")
  rc=0
  out=$(timeout 60 ./target/debug/examples/elfrun "$work/cases.so" 0x0 0x0 --entry "$entry" --jni --jni-class java/lang/String 2>&1) || rc=$?
  echo "jniref: case_jni_$case at $entry exits $rc, expected $want"
  echo "$out" | grep -E "^jni:" | sed 's/^/jniref: /' | tail -3
  echo "$out" | grep -E "^stopped at" | sed 's/^/jniref: /' || true
  if [ "$rc" != "$want" ]; then
    echo "jniref: case_jni_$case exited $rc and the entry says $want"
    echo "$out" | tail -5
    exit 1
  fi
  case "$out" in
    *"$line"*) ;;
    *) echo "jniref: case_jni_$case did not print the expected line: $line"; echo "$out" | tail -5; exit 1 ;;
  esac
  if [ "$value" != "-" ]; then
    case "$out" in
      *"x0 $value"*) ;;
      *) echo "jniref: case_jni_$case did not answer x0 $value"; echo "$out" | tail -5; exit 1 ;;
    esac
  fi
}

# A local reference is promoted, the local is deleted, and the global still answers with its class: the class
# record this runner made, not a class from a VM.
check global_survives 0 "GetObjectClass(0x1fffb010) answers the class handle" 0x1fffc800
# The same handle used after its local was deleted.
check stale 5 "the reference is not live" -
# A local passed to DeleteGlobalRef, and a global passed to DeleteLocalRef.
check wrong_kind_local 6 "the handle is a local reference and this call takes a global one" -
check wrong_kind_global 6 "the handle is a global reference and this call takes a local one" -
# GetObjectClass with the null the interface forbids.
check null_class 5 "the interface requires a non-null object here" -
# Null to both delete calls does nothing, and the case's own answer proves the run carried on.
check null_delete 0 "DeleteLocalRef of null" 0x1

echo "jniref: six cases, each answer the one this runner defines; this is not a VM and not JNI compatibility"
