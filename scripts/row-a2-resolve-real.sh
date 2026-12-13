#!/usr/bin/env bash
# A2's first row: the released object's imports answered by the platform rather than by a made-up address (entry 338).
#
# `relocate.rs` (entry 337) proves the loader's arithmetic with a synthetic resolver. This row replaces the answers with
# the host's own: every import is looked up with dlsym(RTLD_DEFAULT, name), the object is relocated with those answers,
# and every slot that names a symbol the platform has is compared with the address the platform gave. The classes are
# printed separately - platform-answered slots, synthetic slots, and the RELATIVE slots that name no symbol at all - and
# the total comes last, so a reader can see what was counted and what was not.
#
# The population is libmain.so, the pinned Dolphin object: 348 undefined symbols. It is not the A5 target's 818 across
# libluanti.so and libc++_shared.so, and this row makes no claim about those.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
# Linux-guarded for one named reason: the probe calls `dlsym(RTLD_DEFAULT, name)` from the C library, which Windows
# does not have. The relocation half is portable; the resolution half needs a `GetProcAddress` path before this row can
# run there, and until it has one the guard says which mechanism is missing rather than "this row needs Linux".
require_linux "a2 resolve real" "the probe asks the platform for each import with dlsym, which Windows does not have"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/android-object.sh > /dev/null || { echo "a2 resolve real: could not fetch the pinned object"; exit 1; }
so=target/android-object/libmain.so
[ -f "$so" ] || { echo "a2 resolve real: no object at $so after fetching it"; exit 1; }

set +e
out=$(cargo run -q -p anyandroid-loader --example resolve_real -- "$so" 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "a2 resolve real: a slot disagreed with the platform's own answer, or the object did not load"; exit 1; }

for line in \
  "resolve_real: 348 import(s): 271 answered by the platform, 77 synthetic" \
  "resolve_real: 49929 slot(s) checked, 0 mismatched"
do
  grep -qxF "$line" <<< "$out" || { echo "a2 resolve real: the probe did not say: $line"; exit 1; }
done

# The names that look resolved and are not the same function. Both directions are asserted: a bionic spelling the host
# answers under another name, and one the host has no equivalent for at all.
grep -qxF "resolve_real: __errno is imported; the host's spelling is __errno_location" <<< "$out" ||
  { echo "a2 resolve real: __errno was not reported with the host's spelling"; exit 1; }
grep -qxF "resolve_real: __sF is imported and the host has no equivalent; it has to be implemented, not forwarded" <<< "$out" ||
  { echo "a2 resolve real: __sF was not reported as having no equivalent"; exit 1; }

echo "a2 resolve real: 348 import(s) of the released object are classified, and every slot naming a platform symbol holds the platform's own address"
