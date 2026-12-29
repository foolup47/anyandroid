#!/usr/bin/env bash
# The shim's four numbers are printed by a row, so an entry that quotes them has a log line behind it (entry 485).
#
# The defect: entry 485 quoted `378 required at LIBC, implemented 46, forwarded 332, trapped 0` from a build line.
# `scripts/shim-versions.py` prints it, and every row that runs `scripts/build-shim.sh` redirects that output to a file or
# to /dev/null, so the 484 gate-linux log contains `required at LIBC` zero times: the entry quoted something no log carried.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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
# The capture must not be able to end the row. `line=$(... | grep ... | tail -1)` under `set -euo pipefail` aborts the
# assignment when grep matches nothing, so this row used to exit 1 without printing the line below - a row written to say
# why it failed could not say why it failed (docs/DECISIONS.md entry 601). The script's own exit status is captured too, so
# a shim-versions.py that dies says so rather than looking like a build with no numbers in it.
status=0
output=$(SHIM_GUEST="$guest" python3 scripts/shim-versions.py 2>&1) || status=$?
line=$(printf '%s\n' "$output" | grep -E 'required at LIBC' | tail -1 || true)
if [ -z "$line" ]; then
  if [ "$status" -ne 0 ]; then
    echo "shim versions numbers: scripts/shim-versions.py exited $status and printed no 'required at LIBC' line for guest $guest: $(printf '%s' "$output" | tail -2 | tr '\n' ' ')"
  elif [ ! -f target/shim-build/versions_gen.c ]; then
    echo "shim versions numbers: there is no shim build at target/shim-build/versions_gen.c, so nothing was measured for guest $guest; the rows that build the shim run earlier in the gate"
  else
    echo "shim versions numbers: scripts/shim-versions.py printed no 'required at LIBC' line for guest $guest"
  fi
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

# The counts above say how many names landed at bionic's node and nothing about which. A name can leave the shared object
# and the counts stay the same, which is what happened when the six C bodies moved into the crate: the .so linked, the
# numbers read the same, and `strlcpy` and `wcslcpy` were undefined in it. So the six names that moved are asked for by
# name here, and the row prints what it found for each rather than that it found something (docs/DECISIONS.md entry 862).
so=${SHIM_SO:-target/debug/libanyandroid_shim.so}
[ -f "$so" ] || { echo "shim versions numbers: there is no $so to read the six names from"; exit 1; }
missing=0
for name in strlcpy strlcat wcslcpy wcslcat __strlen_chk __strlcpy_chk; do
  found=$(nm -D --defined-only "$so" | awk -v n="$name" '$3 == n"@@LIBC" { print $2 }' | head -1)
  if [ -z "$found" ]; then
    echo "shim versions numbers: $name is not defined at LIBC in $so, so a guest importing it would not find it"
    missing=$((missing + 1))
  else
    echo "shim versions numbers: $name is $found at LIBC in $so"
  fi
done
if [ "$missing" -ne 0 ]; then
  echo "shim versions numbers: $missing of the six names the crate carries are not at LIBC in $so"
  exit 1
fi
echo "shim versions numbers: the six names the crate carries are each defined at LIBC in $so, read by name from nm"
