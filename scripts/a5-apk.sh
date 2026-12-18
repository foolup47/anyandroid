#!/usr/bin/env bash
# The pinned APK, or a failure that says what came back instead.
#
# Why this is a step of its own: on dce7273 the pinned APK downloaded as 157 bytes instead of 39458110 and four rows went red
# on it - the three that use the APK and the fence whose quoted lines those rows would have printed. The guard was right and
# the fetch was not, so the fetch is retried once and checked against the pin before any row reads the file, and a wrong
# download costs seconds and one clear line instead of a full red gate and four confusing ones
# (docs/DECISIONS.md entry 539).
#
# What it does not do: weaken the check. A download that does not match the pin is a failure with its own exit status, and the
# bytes that came back are printed - the count and the first bytes, because 157 bytes is almost certainly an error page and
# knowing that saves the next reader the ten minutes this cost.
set -euo pipefail
cd "$(dirname "$0")/.."

url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
# 43564723, measured on the cached file whose sha256 is the pin. 39458110 is a real pinned size in this tree
# and it belongs to a different file - `de.blinkt.openvpn_225.apk`, which row-a5-forwarded.sh pins and is right to
# pin. Two APKs, two sizes, and quoting one for the other is how a check that can only fail gets written.
size=43564723
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk

check() {
  local file=$1
  local got_sha got_size
  got_sha=$(sha256sum "$file" | cut -d' ' -f1)
  got_size=$(wc -c < "$file" | tr -d ' ')
  if [ "$got_sha" = "$sha" ] && [ "$got_size" = "$size" ]; then
    return 0
  fi
  echo "a5 apk: the bytes at $file are not the pinned APK: $got_size byte(s) and sha256 $got_sha, and the pin is $size byte(s) and sha256 $sha" >&2
  echo "a5 apk: the first 200 byte(s) of what came back, so an error page is recognisable as one:" >&2
  head -c 200 "$file" | od -c | head -8 | sed 's/^/  /' >&2
  return 1
}

if [ -f "$apk" ] && check "$apk"; then
  printf '%s\n' "$apk"
  exit 0
fi
if [ -f "$apk" ]; then
  echo "a5 apk: the cached file is not the pinned one, so it is removed rather than read by a row" >&2
  rm -f "$apk"
fi
if ! command -v curl >/dev/null 2>&1; then
  echo "a5 apk: curl is not on PATH and no pinned APK is cached at $apk, so there are no bytes to check" >&2
  exit 1
fi
attempt=1
while [ "$attempt" -le 2 ]; do
  if curl -sS -L --max-time 180 -o "$apk.part" "$url"; then
    if check "$apk.part"; then
      mv "$apk.part" "$apk"
      printf '%s\n' "$apk"
      exit 0
    fi
  else
    echo "a5 apk: the fetch from $url failed on attempt $attempt" >&2
  fi
  rm -f "$apk.part"
  if [ "$attempt" -eq 1 ]; then
    echo "a5 apk: retrying the fetch once, because a flaky download should cost seconds rather than a red gate" >&2
  fi
  attempt=$((attempt + 1))
done
echo "a5 apk: the pinned APK could not be fetched from $url in two attempts, so the rows that need it were not run" >&2
exit 1
