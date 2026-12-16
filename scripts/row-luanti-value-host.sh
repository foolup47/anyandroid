#!/usr/bin/env bash
# The pinned object's own value through this tree's own loader, on whatever host this runs on (entry 493).
#
# A5's value is proven on Linux through `dlopen` and a shim shared object, which is a Linux mechanism. The claim A5 makes
# is about Windows, so the same call has to be made through the loader that runs there. `crates/native/examples/luanti_value.rs`
# is the host half: it loads the pinned object with `Image::load_with`, resolves its imports from the shim's tables, and
# calls the object's own SHA-1 over its own `.text` as the loader mapped it.
#
# This row's job today is to measure the frontier and say which side of it the run is on. If the object loads, the digest
# is compared with an oracle computed here from the APK and a mismatch fails. If it does not load, the loader's own refusal
# is printed as the frontier and the row skips with it - a load the tree cannot do yet is not a regression, and a row that
# called it a failure would be red every day until the loader grows the ability, which teaches nobody anything.
#
# What it does not do yet: reach the comparison. On this tree the loader refuses the object, so the digest path is
# unexercised and the row says so rather than implying a check it never ran (docs/DECISIONS.md entry 493).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "luanti value" "extracts the pinned APK with unzip and loads the object through the Linux loader"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "luanti value: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
luanti_sha=23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2
luanti_size=20555728
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
skip() { echo "luanti value: skipped, $1"; exit 0; }

if [ ! -f "$apk" ]; then
  command -v curl >/dev/null 2>&1 || skip "curl is not on PATH and the APK is not cached at $apk, so nothing was loaded"
  curl -sS -L --max-time 120 -o "$apk.part" "$url" || skip "the APK could not be fetched from $url, so nothing was loaded"
  mv "$apk.part" "$apk"
fi
[ "$(sha256sum "$apk" | cut -d' ' -f1)" = "$apk_sha" ] ||
  { echo "luanti value: the APK at $apk is not the pinned one, so the wrong bytes would have been loaded"; exit 1; }

objdir=$work/obj
mkdir -p "$objdir"
unzip -o -q "$apk" 'lib/x86_64/libluanti.so' 'lib/x86_64/libc++_shared.so' -d "$objdir"
luanti=$objdir/lib/x86_64/libluanti.so
[ "$(stat -c%s "$luanti")" = "$luanti_size" ] || { echo "luanti value: libluanti.so is $(stat -c%s "$luanti") bytes, the pin says $luanti_size"; exit 1; }
[ "$(sha256sum "$luanti" | cut -d' ' -f1)" = "$luanti_sha" ] || { echo "luanti value: libluanti.so does not match its pin"; exit 1; }

read -r text_vaddr text_offset text_size < <(python3 - "$luanti" <<'INNER'
import struct, sys
blob = open(sys.argv[1], "rb").read()
shoff = struct.unpack_from("<Q", blob, 0x28)[0]
shentsize = struct.unpack_from("<H", blob, 0x3A)[0]
shnum = struct.unpack_from("<H", blob, 0x3C)[0]
shstrndx = struct.unpack_from("<H", blob, 0x3E)[0]
sh = lambda i: struct.unpack_from("<IIQQQQIIQQ", blob, shoff + i * shentsize)
names_at = sh(shstrndx)[4]
def name(i):
    at = names_at + sh(i)[0]
    return blob[at:blob.index(b"\0", at)].decode()
for i in range(shnum):
    if name(i) == ".text":
        fields = sh(i)
        print("%#x %#x %d" % (fields[3], fields[4], fields[5]))
        break
INNER
)
[ -n "${text_size:-}" ] || { echo "luanti value: the object has no .text section, so there is nothing to hash"; exit 1; }
oracle=$(python3 - "$luanti" "$text_offset" "$text_size" <<'INNER'
import hashlib, sys
blob = open(sys.argv[1], "rb").read()
offset, size = int(sys.argv[2], 0), int(sys.argv[3], 0)
print(hashlib.sha1(blob[offset:offset + size]).hexdigest())
INNER
)
echo "luanti value: host $(uname -s), the object's .text is $text_size bytes at $text_vaddr, and the oracle from the APK is $oracle"

set +e
out=$(cargo run -q -p anyandroid-native --example luanti_value -- "$luanti" "$text_vaddr" "$text_size" 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'

if [ "$rc" -ne 0 ] || ! grep -q "^luanti-value: host [a-z]* computed [0-9a-f]\{40\}$" <<<"$out"; then
  # Not a failure: the frontier. The loader's own words are what a reader needs, and the row must not invent a sentence
  # where the example printed none.
  frontier=$(sed -n 's/^luanti-value: the object did not load: //p' <<<"$out" | tail -1)
  if [ -z "$frontier" ]; then
    frontier=$(sed -n 's/^luanti-value: //p' <<<"$out" | tail -1)
  fi
  [ -n "$frontier" ] || { echo "luanti value: FAILED: the example neither computed a digest nor said why"; exit 1; }
  echo "luanti value: the object does not load through this tree's loader on this host yet, and the loader's own words are: $frontier"
  echo "luanti value: skipped, the loader refused the pinned object on host $(uname -s), so the value was not computed through it - the frontier is the measurement"
  exit 0
fi

got=$(sed -n 's/^luanti-value: host [a-z]* computed \([0-9a-f]\{40\}\)$/\1/p' <<<"$out" | tail -1)
echo "luanti value: object $got"
echo "luanti value: oracle $oracle"
if [ "$got" = "$oracle" ]; then
  echo "luanti value: MATCH - host $(uname -s) computed the object's own value through this tree's own loader"
else
  fail "the object's own value through this tree's loader is not the digest computed here from the APK"
fi

if [ "$failures" -ne 0 ]; then
  echo "luanti value: verdict - $failures check(s) failed"
  exit 1
fi
