#!/bin/bash
# The value that goes into cl's INCLUDE, or a refusal (docs/DECISIONS.md entry 734).
#
# Why this is its own script: the conversion was made, and the row that was supposed to witness it grepped build-shim-dll.sh
# for the variable's spelling. The verifier kept both call sites spelled exactly as they were and made the VALUE unconverted -
# `crt_include_win="$crt_include"` - and the row stayed green. A check on the spelling of a handover is not a check on the
# value handed over. This script's standard output IS the value, so a row can drive it and compare bytes.
#
#   scripts/shim-cl-include.sh "<;-separated list as derived>"  -> prints the Windows-form list, or refuses with exit 1
# The script's own directory by parameter expansion, not `dirname`: the row that drives this runs it with a PATH holding only
# bash and tr, so an external `dirname` would not be there and the source would silently fail (docs/DECISIONS.md entry 734).
here=${0%/*}
. "$here/shim-path.sh"
list="${1-}"
if [ -z "$list" ]; then
  echo "shim-cl-include: no include path was derived, so there is nothing to give cl and a build that proceeded would fail on windows.h" >&2
  exit 1
fi
converted=$(shim_win_path_list "$list") || {
  echo "shim-cl-include: refusing: the include path cannot be converted to Windows form, so cl would answer C1083: $list" >&2
  exit 1
}
printf '%s\n' "$converted"
