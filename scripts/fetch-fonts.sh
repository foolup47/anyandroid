#!/usr/bin/env bash
# Download the fonts AnyAndroid renders text with into assets/fonts (not stored in the repo: 3.3 MB).
# Pinned to a google/fonts commit and verified by sha256. All three are SIL OFL 1.1 (texts in assets/fonts/OFL-*.txt).
# Roboto has no Arabic and no emoji, so Noto Sans Arabic and Noto Emoji (monochrome) are the fallbacks.
set -euo pipefail
cd "$(dirname "$0")/.."
C=4662aa00aa3cbe69de11428b65ead922c2ab9683
B=https://raw.githubusercontent.com/google/fonts/$C
get() { # url-path file sha256
  [ -f "assets/fonts/$2" ] && echo "$3  assets/fonts/$2" | sha256sum -c - >/dev/null 2>&1 && return 0
  curl -fsSL -o "assets/fonts/$2" "$B/$1"
  echo "$3  assets/fonts/$2" | sha256sum -c - >/dev/null || { echo "checksum mismatch: $2"; exit 1; }
}
get 'ofl/roboto/Roboto%5Bwdth%2Cwght%5D.ttf' Roboto.ttf d7598e12c5dbef095ff8272cfc55da0250bd07fbdecbac8a530b9b277872a134
get 'ofl/notosansarabic/NotoSansArabic%5Bwdth%2Cwght%5D.ttf' NotoSansArabic.ttf 63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e
get 'ofl/notoemoji/NotoEmoji%5Bwght%5D.ttf' NotoEmoji.ttf de6c18832938afc99caf132b39d6a30a19bac7f2e812e28db2535b4608d27551
# Monospace, for android:typeface="monospace" (docs/DECISIONS.md entry 73).
get 'ofl/robotomono/RobotoMono%5Bwght%5D.ttf' RobotoMono.ttf 66a80e79d17e4c7cabd162e2916578a4cc08fd19eef6e2a643305eae9c567b2b
echo "fonts ok"
