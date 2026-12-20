#!/usr/bin/env bash
# The AAsset surface end to end against a real asset: registered by name, opened, read, and compared byte for byte.
#
# The registry is ours - the runtime parses the APK's assets/ and calls anyandroid_asset_register - so this row takes an
# asset out of the pinned APK with unzip, registers it through the shim, and compares what the shim returns with the
# file's own bytes. A registry that answers the right length and the wrong contents passes every count and fails here
# (docs/DECISIONS.md entry 349).
#
# Linux-guarded: it builds a C harness and dlopens the shim to reach the surface from outside a guest.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim assets" "builds a C harness and dlopens the shim to call the AAsset surface from outside a guest"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /tmp/shim-assets-build.log 2>&1 || { echo "shim assets: the shim did not build"; tail -5 /tmp/shim-assets-build.log; exit 1; }
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim assets: no shim at $shim after the build"; exit 1; }

bash scripts/android-object.sh > /dev/null || { echo "shim assets: could not fetch the pinned APK"; exit 1; }
apk=$(ls target/android-object/*.apk | head -1)
[ -n "$apk" ] || { echo "shim assets: no APK under target/android-object"; exit 1; }

asset=assets/Sys/Shaders/brighten.glsl
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
unzip -p "$apk" "$asset" > "$d/asset.bin" || { echo "shim assets: $asset is not in $apk"; exit 1; }
[ -s "$d/asset.bin" ] || { echo "shim assets: $asset came out empty"; exit 1; }
size=$(stat -c %s "$d/asset.bin")
digest=$(sha256sum "$d/asset.bin" | cut -d' ' -f1)
echo "shim assets: $asset is $size byte(s) out of the pinned APK, sha256 $digest"
# Pinned, not printed: an asset that moves under a pinned APK is either a pin this project got wrong or a file that
# changed, and either way the row has to say so rather than print a new number and pass (entry 353).
pinned_size=43
pinned_digest=a96cff0566d65304a9e4763e5c338c292390f79eecfb0faea26a32f7c8b0253e
[ "$size" = "$pinned_size" ] || { echo "shim assets: $asset is $size byte(s) in this APK and this row was written against $pinned_size; the asset in the APK is no longer the bytes this row was written against"; exit 1; }
[ "$digest" = "$pinned_digest" ] || { echo "shim assets: $asset has sha256 $digest in this APK and this row was written against $pinned_digest; the asset in the APK is no longer the bytes this row was written against"; exit 1; }

cc -o "$d/harness" scripts/shim-asset-harness.c -ldl 2> "$d/cc.log" || { echo "shim assets: the harness did not compile"; cat "$d/cc.log"; exit 1; }
set +e
out=$("$d/harness" "$PWD/$shim" "$asset" "$d/asset.bin" 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "shim assets: the harness failed"; exit 1; }

for line in \
  "harness: length $size, file $size" \
  "harness: read $size byte(s) of a $size-byte asset when asked for $((size + 1))" \
  "harness: the bytes are the file's bytes" \
  "harness: read at the end returned 0" \
  "harness: opening an unregistered name answered null" \
  "harness: a seek to -1 from the start answered -1"
do
  grep -qxF "$line" <<< "$out" || { echo "shim assets: the harness did not say: $line"; exit 1; }
done
grep -qF "shim: AAssetManager_open: no asset is registered under no/such/asset" <<< "$out" ||
  { echo "shim assets: the shim did not name the asset it could not find"; exit 1; }

echo "shim assets: the AAsset surface returns a real asset's bytes byte for byte, and refuses an unregistered name by name"
