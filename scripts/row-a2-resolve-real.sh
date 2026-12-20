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
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
# No host guard: the probe asks the platform on both - `dlsym(RTLD_DEFAULT, name)` on unix, and on Windows the same
# question through `GetModuleHandleA`/`GetProcAddress` over the main module, the C runtime and the system libraries.
# The two scopes are not identical, so the exact class counts are asserted on Linux only; on Windows the row asserts
# the structure - every slot checked, none mismatched, the parts summing to the total - and prints its own counts.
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

grep -qxF "resolve_real: 49929 slot(s) checked, 0 mismatched" <<< "$out" ||
  { echo "a2 resolve real: the probe did not check every slot with none mismatched"; exit 1; }

# The class counts are this host's: dlsym's global scope and GetProcAddress's module walk do not answer the same set.
if [ "$platform" = "Linux" ]; then
  grep -qxF "resolve_real: 348 import(s): 271 answered by the platform, 77 synthetic" <<< "$out" ||
    { echo "a2 resolve real: the platform answered a different number of imports than it did when this row was written"; exit 1; }
else
  grep -qE '^resolve_real: 348 import\(s\): [0-9]+ answered by the platform, [0-9]+ synthetic$' <<< "$out" ||
    { echo "a2 resolve real: the probe did not classify all 348 imports"; exit 1; }
  answered=$(sed -nE 's/^resolve_real: 348 import\(s\): ([0-9]+) answered by the platform, ([0-9]+) synthetic$/\1 \2/p' <<< "$out")
  [ -n "$answered" ] || { echo "a2 resolve real: no class line to add up"; exit 1; }
  set -- $answered
  [ "$(( $1 + $2 ))" = 348 ] || { echo "a2 resolve real: the classes do not add up to 348"; exit 1; }
fi

# The names that look resolved and are not the same function. Which spelling a host answers to is a property of that
# host - Windows has no __errno_location and no __errno either - so the row asserts the shape every host must produce:
# each name is reported, with one of the three outcomes the probe knows. The exact wording is asserted on Linux only,
# because it was measured there; a row that asserts wording on a host it has not run on is a row that fails for a
# reason that is not a defect (docs/DECISIONS.md entry 340).
alias_line() {
  name=$1
  line=$(grep -F "resolve_real: $name is imported" <<< "$out" | head -1)
  [ -n "$line" ] || { echo "a2 resolve real: $name was not reported at all"; exit 1; }
  case "$line" in
    *"the host's spelling is "*) ;;
    *"the host has no equivalent"*) ;;
    *"the host has neither it nor "*) ;;
    *) echo "a2 resolve real: $name was reported in a shape this row does not know: $line"; exit 1 ;;
  esac
  echo "$line"
}
alias_line __errno
alias_line __sF
alias_line __ctype_get_mb_cur_max
alias_line __cxa_thread_atexit_impl
if [ "$platform" = "Linux" ]; then
  grep -qxF "resolve_real: __errno is imported; the host's spelling is __errno_location" <<< "$out" ||
    { echo "a2 resolve real: __errno was not reported with the host's spelling on the host where that was measured"; exit 1; }
  grep -qxF "resolve_real: __sF is imported and the host has no equivalent; it has to be implemented, not forwarded" <<< "$out" ||
    { echo "a2 resolve real: __sF was not reported as having no equivalent on the host where that was measured"; exit 1; }
fi

echo "a2 resolve real: 348 import(s) of the released object are classified, and every slot naming a platform symbol holds the platform's own address"
