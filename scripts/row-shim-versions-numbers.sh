#!/usr/bin/env bash
# The shim's four numbers are printed by a row, so an entry that quotes them has a log line behind it (entry 485).
#
# The defect: entry 485 quoted `378 required at LIBC, implemented 46, forwarded 332, trapped 0` from a build line.
# `scripts/shim-versions.py` prints it, and every row that runs `scripts/build-shim.sh` redirects that output to a file or
# to /dev/null, so the 484 gate-linux log contains `required at LIBC` zero times: the entry quoted something no log carried.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*)
    echo "shim versions numbers: skipped, the shim this row reads is built on Linux and this host is $platform"
    exit 0
    ;;
esac
guest=${SHIM_GUEST:-luanti}
line=$(SHIM_GUEST="$guest" python3 scripts/shim-versions.py 2>&1 | grep -E 'required at LIBC' | tail -1)
if [ -z "$line" ]; then
  echo "shim versions numbers: scripts/shim-versions.py printed no 'required at LIBC' line for guest $guest"
  exit 1
fi
echo "shim versions numbers: guest $guest: $line"
numbers=$(sed -n 's/.*required at LIBC, implemented \([0-9]*\), forwarded \([0-9]*\), trapped \([0-9]*\).*/\1 \2 \3/p' <<<"$line")
required=$(sed -n 's/.*build-shim: \([0-9]*\) required at LIBC.*/\1/p' <<<"$line")
set -- $numbers
if [ -z "$required" ] || [ "$#" -ne 3 ]; then
  echo "shim versions numbers: the line does not carry the four numbers this row is about: $line"
  exit 1
fi
echo "shim versions numbers: required $required, implemented $1, forwarded $2, trapped $3, printed here so the entry's quote is row output"
