#!/usr/bin/env bash
# A5 step 1: the bytes the stage stands on, pinned and named (docs/DECISIONS.md entry 483).
#
# A5's sentence is about a released app whose own x86_64 native code produces a value Java could not have produced. Every
# later step reads the same object, so the object has to be a fixed input rather than whatever a download returns today:
# the APK is pinned by sha256, the object inside it is named with its own sha256 and size, and a digest that does not match
# the pin fails the row because the artifact changed. An artifact that cannot be fetched is a declared skip, not a failure,
# so a green gate never implies this row ran - it prints which it did.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
echo "a5 luanti inputs: the pin is Luanti 5.18.1 (versionCode 5180001), $url, apk sha256 $apk_sha"

# The APK is a step of its own: fetched, retried once, and checked against the pin before this row reads it
# (docs/DECISIONS.md entry 539).
# The fetch's exit status says which failure this was: 3 is "the bytes never came", an environment, and skips; anything
# else is "the bytes came and are not the pinned APK", a defect, and reds. Collapsing the two reds a runner without a
# network and hides a changed pin behind the same line (docs/DECISIONS.md entries 688 and 690).
fetch_rc=0
apk=$(bash scripts/a5-apk.sh) || fetch_rc=$?
if [ "$fetch_rc" -ne 0 ]; then
  # The captured text first, then the row's own line: a diagnostic that went into the capture would otherwise be
  # printed by nobody, which is the shape this step exists to remove (docs/DECISIONS.md entry 539).
  printf '%s\n' "$apk" >&2
  if [ "$fetch_rc" -eq 3 ]; then
    echo "a5 luanti inputs: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch's own reason is above" >&2
    exit 0
  fi
  echo "a5 luanti inputs: FAILED: the pinned APK came back as other bytes (exit $fetch_rc), so the pinned input changed under us; the fetch's own reason is above" >&2
  exit 1
fi

size=$(stat -c %s "$apk")
sha=$(sha256sum "$apk" | cut -d' ' -f1)
if [ "$sha" != "$apk_sha" ]; then
  echo "a5 luanti inputs: the APK at $apk has sha256 $sha and the pin is $apk_sha, so these are not the bytes A5 is about"
  exit 1
fi
echo "a5 luanti inputs: the APK is $size bytes and its sha256 is the pin, $sha"

python3 - "$apk" <<'INNER'
import hashlib, sys, zipfile
apk = sys.argv[1]
with zipfile.ZipFile(apk) as z:
    names = sorted(n for n in z.namelist() if n.startswith("lib/x86_64/") and n.endswith(".so"))
    if not names:
        print("a5 luanti inputs: the APK carries no lib/x86_64 object, so there is nothing for this stage to run")
        sys.exit(1)
    for name in names:
        data = z.read(name)
        print(f"a5 luanti inputs: object {name} {len(data)} bytes sha256 {hashlib.sha256(data).hexdigest()}")
INNER
echo "a5 luanti inputs: the pinned APK and every x86_64 object inside it are named by sha256 above"
