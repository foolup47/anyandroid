#!/usr/bin/env bash
# The ARM64 object the coverage and drift figures are counted over, fetched by the row that needs it.
#
# Why this exists: both rows defaulted to /tmp/libluanti-arm64.so, a path that exists on the builder's host and nowhere in
# any workflow, so on CI they skipped and the headline coverage figure was never measured on the runner - and entry 684 said
# "so drift is measured on CI" when it was not (docs/DECISIONS.md entries 684 and 686). The a5 rows already fetch this
# object out of the pinned Minetest APK; this is the same fetch in one place, with the object's sha256 printed so a reader
# knows which bytes a figure is about.
#
#   scripts/arm64-object.sh [--print]   -> prints the path on stdout, everything else on stderr
#
# The object is cached under $A5_CACHE (default $HOME/.cache/a5) beside the APK, keyed by the digest in its name, so a
# second row in the same run reuses it and a host with no network still works once the APK is there.
#
# The fetch is attempted twice, and only when the failure is an environment (docs/DECISIONS.md entry 715). A failure that
# says the pinned input changed is not retried: retrying that would hide the one failure which means the figures describe
# other bytes than the ones on disk.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
cache=${A5_CACHE:-$HOME/.cache/a5}
want=468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1
# The size is a second check, because two different failures have happened here: bytes that were not the pinned object, and
# an object nobody else could reach. A digest alone tells a reader what the bytes are; the size tells a reader whether the file
# they have is the same file even before hashing it (docs/DECISIONS.md entry 734).
want_size=19544336
out=$cache/libluanti-arm64-$want.so
if [ -f "$out" ] && [ "$(sha256sum "$out" | cut -d' ' -f1)" = "$want" ] && [ "$(stat -c %s "$out")" = "$want_size" ]; then
  echo "arm64 object: $out sha256 $want, $want_size bytes, from the cache" >&2
  echo "$out"
  exit 0
fi
mkdir -p "$cache"
# The seam: the row that proves the retry drives this without a network. Nothing in the tree sets it.
apk_cmd=${A5_APK_CMD:-bash scripts/a5-apk.sh}
apk_file=$cache/net.minetest.minetest_5180001.apk
reason=""

fetch_once() {  # 0 fetched, 1 the pinned input changed, 3 an environment
  local apk_rc=0 apk got
  apk=$($apk_cmd 2>&1 >/dev/null) || apk_rc=$?
  # Exit 1 from the APK fetch means bytes came back that are not the pinned APK: the pinned input changed under us, and this
  # script passes that on as its own exit 1 so the row that called it reds. Anything else is an environment - no network, no
  # mirror - and stays exit 3, which the rows turn into a skip with that reason (docs/DECISIONS.md entry 688).
  if [ "$apk_rc" -eq 1 ]; then
    reason="the pinned APK came back as other bytes; scripts/a5-apk.sh said: $(printf '%s' "$apk" | tail -2 | tr '\n' ' ')"
    return 1
  fi
  if [ ! -f "$apk_file" ]; then
    reason="the pinned APK is not at $apk_file, so the object could not be fetched, which is an environment; scripts/a5-apk.sh said: $(printf '%s' "$apk" | tail -2 | tr '\n' ' ')"
    return 3
  fi
  python3 - "$apk_file" "$out" <<'PYEXTRACT'
import sys, zipfile
apk, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    data = z.read('lib/arm64-v8a/libluanti.so')
open(out, 'wb').write(data)
PYEXTRACT
  got=$(sha256sum "$out" | cut -d' ' -f1)
  if [ "$got" != "$want" ]; then
    reason="the APK's lib/arm64-v8a/libluanti.so is sha256 $got, and the figures in the entries are counted over $want, so nothing is measured over these bytes"
    return 1
  fi
  reason="$out sha256 $want, $(( $(wc -c < "$out") )) bytes out of $apk_file"
  return 0
}

rc=0
fetch_once || rc=$?
if [ "$rc" -eq 0 ]; then
  rm -f target/fetch-failed
  echo "arm64 object: attempt 1 of 1 succeeded: $reason" >&2
elif [ "$rc" -eq 1 ]; then
  echo "arm64 object: attempt 1 of 1 failed and is not retried: $reason" >&2
  exit 1
else
  echo "arm64 object: attempt 1 of 2 failed: $reason" >&2
  rc=0
  fetch_once || rc=$?
  if [ "$rc" -eq 0 ]; then
    echo "arm64 object: attempt 2 of 2 succeeded: $reason" >&2
  elif [ "$rc" -eq 1 ]; then
    echo "arm64 object: attempt 2 of 2 failed and this is not an environment after all: $reason" >&2
    exit 1
  else
    echo "arm64 object: attempt 2 of 2 failed: $reason" >&2
    echo "arm64 object: both attempts failed and this is an environment, so the row that asked for the object skips rather than measuring something else" >&2
    # The state is passed down rather than re-inferred: a row that only reads an object cannot tell "this host was never
    # meant to have one" from "a fetch was attempted here and failed", and those are a skip and a failure respectively
    # (docs/DECISIONS.md entry 757). Two attempts failed above, so this marker says a fetch was attempted.
    mkdir -p target && printf '%s\n' "$reason" > target/fetch-failed
    exit 3
  fi
fi
echo "$out"
