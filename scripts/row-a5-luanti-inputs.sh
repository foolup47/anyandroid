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
if ! apk=$(bash scripts/a5-apk.sh); then
  # The captured text first, then the row's own line: a diagnostic that went into the capture would otherwise be
  # printed by nobody, which is the shape this step exists to remove (docs/DECISIONS.md entry 539).
  printf '%s\n' "$apk" >&2
  echo "a5 luanti inputs: the pinned APK could not be fetched or is not the pinned one, so this row did not run" >&2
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
