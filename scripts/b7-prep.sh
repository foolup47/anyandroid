#!/usr/bin/env bash
# B7 preparation: a real game's own arm64-v8a library, one callable function with a result that can be checked
# without the game, and how far the local loader and interpreter get. This is preparation, not acceptance: there is
# no Java, no Android runtime and no Windows here, and nothing in this script runs the app (docs/DECISIONS.md
# entry 221).
#
# It is not a gate row: it needs the pinned APK, which the gate does not fetch.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/android-object.sh > /dev/null || { echo "b7-prep: could not fetch the pinned apk" >&2; exit 1; }
export PATH="$HOME/.cargo/bin:$PATH"
work=target/b7-prep
apk=target/android-object/org.dolphinemu.dolphinemu_42460.apk
mkdir -p "$work"

if [ ! -f "$apk" ]; then
  echo "b7 prep: no pinned APK at $apk"
  exit 1
fi
echo "b7 prep: apk $apk sha256 $(sha256sum "$apk" | cut -d' ' -f1), $(wc -c < "$apk") bytes"

python3 - "$apk" "$work/libmain.so" <<'PY'
import hashlib, sys, zipfile
apk, out = sys.argv[1], sys.argv[2]
data = zipfile.ZipFile(apk).read("lib/arm64-v8a/libmain.so")
open(out, "wb").write(data)
print("b7 prep: lib/arm64-v8a/libmain.so sha256 %s, %d bytes" % (hashlib.sha256(data).hexdigest(), len(data)))
PY

so=$work/libmain.so
readelf -sW "$so" > "$work/syms.txt"
echo "b7 prep: $(readelf -d "$so" | grep -c NEEDED) NEEDED libraries, $(awk '$4=="FUNC" && $5=="GLOBAL" && $7!="UND"' "$work/syms.txt" | wc -l) exported functions, $(awk '$7=="UND"' "$work/syms.txt" | wc -l) undefined symbols"

symbol() { awk -v want="$1" '$8 == want { print $2; exit }' "$work/syms.txt"; }
at() { printf '0x%x' "0x$(symbol "$1")"; }

cargo build -q -p anyandroid-loader --example elfrun

# A function whose answer is a constant the library's own source defines: LZ4's version number is
# LZ4_VERSION_MAJOR * 100 * 100 + MINOR * 100 + RELEASE, which for 1.9.4 is 10904. The disassembly shows
# `mov w0, #10904`, and that number is the independent expectation, not the run's output.
lz4=$(at LZ4_versionNumber)
echo "b7 prep: LZ4_versionNumber at $lz4, expected 10904 (0x2a98)"
out=$(./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$lz4" --trace-imports --arg0 0 2>&1 || true)
echo "b7 prep: $(echo "$out" | tail -1)"
case "$out" in
  *"stopped at 0x0 after"*"x0 0x2a98"*) ;;
  *) echo "b7 prep: LZ4_versionNumber did not return 10904"; echo "$out" | tail -4; exit 1 ;;
esac
echo "b7 prep: a real game's own arm64 function ran and returned the version its source defines"

# JNI_OnLoad is the entry Android itself calls first. It is given the JavaVM here as null, because this runner has
# no JavaVM, and the first thing it does with it is read its function table: the run is expected to fault, and the
# point of it is to name where.
jni=$(at JNI_OnLoad)
echo "b7 prep: JNI_OnLoad at $jni, called with a null JavaVM"
out=$(./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$jni" --trace-imports --arg0 0 2>&1 || true)
echo "b7 prep: $(echo "$out" | tail -1)"
case "$out" in
  *"TRAP Fault"*) echo "b7 prep: with a null JavaVM JNI_OnLoad faults, which says nothing about the decoder: the argument is the wall, and the slice below hands it a real one" ;;
  *) echo "b7 prep: JNI_OnLoad did not fault, which the entry does not claim"; echo "$out" | tail -4 ;;
esac
# A Dolphin-specific export: the smallest one whose name says what it answers. It is not low dependency, and the run
# says so by stopping on a named bionic call rather than a fault.
gpu=$(at Java_org_dolphinemu_dolphinemu_utils_GpuDriverHelper_00024Companion_supportsCustomDriverLoading)
echo "b7 prep: supportsCustomDriverLoading at $gpu"
out=$(./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$gpu" --trace-imports --arg0 0 2>&1 || true)
echo "b7 prep: $(echo "$out" | tail -1)"

# The smallest JavaVM slice: a JavaVM in guest memory whose table answers GetEnv and whose environment table is a
# wall of slots that stop the run by name. JNI_OnLoad gets past its argument and stops on the first JNI call it
# makes, named.
echo "b7 prep: JNI_OnLoad with a JavaVM this runner builds"
out=$(./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$jni" --trace-imports --jni 2>&1 || true)
echo "$out" | grep -E "^jni:" | sed 's/^/b7 prep: /'
case "$out" in
  *"jni: GetEnv returns JNI_OK"*"is not served, and the run stops here"*) ;;
  *) echo "b7 prep: the JNI slice did not reach a named call"; echo "$out" | tail -4; exit 1 ;;
esac

# FindClass against the class this runner provides, and the same run with nothing provided: the first answers with a
# handle that names the class, the second answers null. Both stop on the next JNI call the library makes, named.
echo "b7 prep: JNI_OnLoad with the class java/lang/String provided"
out=$(./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$jni" --trace-imports --jni --jni-class java/lang/String 2>&1 || true)
echo "$out" | grep -E "^jni:" | sed 's/^/b7 prep: /'
case "$out" in
  *'FindClass("java/lang/String")'*"the class this runner provides"*) ;;
  *) echo "b7 prep: the provided class was not answered"; echo "$out" | tail -4; exit 1 ;;
esac
echo "b7 prep: the same run with nothing provided, which is the missing-class control"
out=$(./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$jni" --trace-imports --jni 2>&1 || true)
echo "$out" | grep -E "^jni:" | sed 's/^/b7 prep: /'
case "$out" in
  *'FindClass("java/lang/String")'*"no class by that name, so the answer is null"*) ;;
  *) echo "b7 prep: the missing-class control did not answer null"; echo "$out" | tail -4; exit 1 ;;
esac

# The guest property service. supportsCustomDriverLoading is a two-part test in the library's own code: it asks
# for ro.build.version.sdk, converts the answer with atoi, and needs at least 28 before it looks for
# /dev/kgsl-3d0 with access. Both parts are the guest's own: the property comes from --property and the path from
# --file, a name or path the caller did not give is answered as missing, and nothing here reads the host's
# properties or answers a fixed success (docs/DECISIONS.md entry 232). The expectation is read off the
# disassembly rather than off the run: zero for a missing property, zero below 28, zero when atoi finds no
# digits, zero when the device node is absent, and one only when both hold.
prop() {
  local want=$1
  shift
  out=$(timeout 60 ./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$gpu" --trace-imports --arg0 0 "$@" 2>&1 || true)
  echo "$out" | grep -E "^property:|^shim: (atoi|access)" | sed 's/^/b7 prep: /'
  echo "b7 prep: $(echo "$out" | tail -1)"
  case "$out" in
    *"x0 $want"*) ;;
    *) echo "b7 prep: supportsCustomDriverLoading did not return $want"; echo "$out" | tail -4; exit 1 ;;
  esac
}
echo "b7 prep: the property the library asks for, observed with nothing configured"
prop 0x0
echo "b7 prep: a value below 28"
prop 0x0 --property ro.build.version.sdk=27
echo "b7 prep: a value atoi reads as zero, with the device node present, which must still be zero"
prop 0x0 --property ro.build.version.sdk=abc --file /dev/kgsl-3d0
echo "b7 prep: 28 with the device node absent"
prop 0x0 --property ro.build.version.sdk=28
echo "b7 prep: 28 with the device node present, which is the only case that answers one"
prop 0x1 --property ro.build.version.sdk=28 --file /dev/kgsl-3d0
echo "b7 prep: the property service is the guest's: five of these six runs differ only in what the caller configured"

# JNI reference lifetime on the pinned object. The runner owns a table of the references it issues: FindClass
# answers with a local reference, NewGlobalRef issues a global one, DeleteLocalRef and DeleteGlobalRef clear the
# live flag, and a handle whose reference was deleted is reported rather than answered
# (docs/DECISIONS.md entry 233). What this measures is how far the library's own JNI_OnLoad gets, not that an
# app runs.
echo "b7 prep: JNI_OnLoad with the reference calls served"
out=$(timeout 60 ./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$jni" --trace-imports --jni --jni-class java/lang/String 2>&1 || true)
echo "$out" | grep -E "^jni:" | sed 's/^/b7 prep: /'
echo "b7 prep: $(echo "$out" | tail -1)"
case "$out" in
  *"NewGlobalRef of 0x"*"a global reference"*) ;;
  *) echo "b7 prep: JNI_OnLoad did not get past NewGlobalRef"; exit 1 ;;
esac
case "$out" in
  *"NewGlobalRef of null answers null"*) ;;
  *) echo "b7 prep: the null class this runner does not provide did not reach NewGlobalRef as null"; exit 1 ;;
esac

echo "b7 prep: this is inspection and fixture execution, not APK acceptance: no Java, no Android runtime, no Windows"
