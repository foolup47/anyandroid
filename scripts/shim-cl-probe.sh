#!/usr/bin/env bash
# The one place cl is asked to compile the probe, so a row can drive the invocation and read the INCLUDE cl actually got.
#
# Why a script: the row that guards this property was wrong three times, and each repair was another grep for how the value
# was spelled rather than a look at what cl received. `scripts/shim-cl-include.sh` records the same lesson at its own head.
# With the invocation here, a row can put a stub `cl` first on PATH, run this, and compare the bytes the stub recorded with
# what the composition printed - which fails an overwritten value, an emptied export line and an emptied probe line in one
# check (docs/DECISIONS.md entry 864).
#
# usage: scripts/shim-cl-probe.sh <cl> <probe.c> <probe.obj> <include>
# Prints the include it handed over, then cl's own output. Exits with cl's status, and with 1 when cl produced no object.
set -uo pipefail
cl_path=${1-}
probe=${2-}
probe_obj=${3-}
include=${4-}
[ -n "$cl_path" ] && [ -n "$probe" ] && [ -n "$probe_obj" ] || {
  echo "shim-cl-probe: usage: shim-cl-probe.sh <cl> <probe.c> <probe.obj> <include>" >&2
  exit 2
}
rm -f "$probe_obj"
echo "shim-cl-probe: handing cl this INCLUDE: $include"
MSYS2_ARG_CONV_EXCL='*' INCLUDE="$include" "$cl_path" -nologo -c -Fo"$probe_obj" "$probe"
status=$?
if [ ! -f "$probe_obj" ]; then
  echo "shim-cl-probe: cl produced no object at $probe_obj" >&2
  exit 1
fi
exit "$status"
