#!/usr/bin/env bash
# The fonts AnyAndroid renders text with, checked rather than fetched.
#
# Why this is not a download any more: on 2026-12-24 a Windows gate died before it started because this script got a 429 from
# a CDN and exited 22, which skipped the fonts step and every step after it, including the whole gate - so a rate limit
# decided whether the loader was measured at all. The set is 3.5 MB of bytes that never move, pinned to a google/fonts commit
# and a sha256 per file, which is a fixed cost in the repository and not accumulation. They are committed now, and this script
# verifies them: the same length-and-sha256 shape the redzone fixture uses, with no network on the gate path
# (docs/DECISIONS.md entry 763).
#
# The four are SIL OFL 1.1 (texts in assets/fonts/OFL-*.txt). Roboto has no Arabic and no emoji, so Noto Sans Arabic and Noto
# Emoji (monochrome) are the fallbacks, and Roboto Mono is for android:typeface="monospace" (docs/DECISIONS.md entry 73).
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/fetch.sh
failures=0
check() { # file sha256 bytes
  local file=assets/fonts/$1 want=$2 size=$3 got_size got_sha
  if [ ! -f "$file" ]; then
    echo "fonts: FAILED: $file is not in the tree, and this script no longer fetches it - the bytes are committed" >&2
    failures=$((failures + 1))
    return
  fi
  got_size=$(wc -c <"$file" | tr -d ' ')
  got_sha=$(sha256_of "$file")
  if [ "$got_size" != "$size" ] || [ "$got_sha" != "$want" ]; then
    echo "fonts: FAILED: $file is $got_size byte(s) sha256 $got_sha, and the pin is $size byte(s) sha256 $want" >&2
    failures=$((failures + 1))
    return
  fi
  echo "fonts: $file is $got_size byte(s) sha256 $got_sha, which is the pin"
}
check Roboto.ttf d7598e12c5dbef095ff8272cfc55da0250bd07fbdecbac8a530b9b277872a134 488584
check NotoSansArabic.ttf 63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e 844676
check NotoEmoji.ttf de6c18832938afc99caf132b39d6a30a19bac7f2e812e28db2535b4608d27551 1982596
check RobotoMono.ttf 66a80e79d17e4c7cabd162e2916578a4cc08fd19eef6e2a643305eae9c567b2b 183700
if [ "$failures" -ne 0 ]; then
  echo "fonts: $failures file(s) are not the pinned bytes" >&2
  exit 1
fi
echo "fonts ok: four files, each its pinned length and digest, and nothing on this path reaches the network"
