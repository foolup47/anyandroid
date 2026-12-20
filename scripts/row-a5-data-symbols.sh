#!/usr/bin/env bash
# The A5 population classified by what the host's own tables say each name is: a function, a data object, or nothing.
#
# The shim's build census counts a name as "left to the host" when the host's tables have the name at all. It does not
# say what the name is there, and forwarding a data object to a function address (or the reverse) is the silent-damage
# case: a guest that imports `__sF` and receives the address of machine code reads a FILE object out of instructions.
# This row reads the host's dynamic symbol tables with `readelf` and prints the classes, the alias family, and the
# total last, so the parts have to add up.
#
# The population is the A5 target - libluanti.so and libc++_shared.so, the census the shim is built against - and the
# output says so. It is not libmain.so's 348, and the two populations are never added together.
#
# Linux-guarded for one named reason: it reads the host's own ELF tables with readelf and finds them with ldconfig.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "a5 data symbols" "reads the host's dynamic symbol tables with readelf and finds them with ldconfig"
cd "$(dirname "$0")/.."

set +e
out=$(python3 scripts/a5-data-symbols.py 2>&1)
rc=$?
set -e
echo "$out"
[ "$rc" = 0 ] || { echo "a5 data symbols: the census could not be classified"; exit 1; }

grep -qE '^a5 data symbols: host C library .+' <<< "$out" ||
  { echo "a5 data symbols: the row did not say which host C library answered"; exit 1; }

for line in \
  "a5 data symbols: implemented by the shim 67" \
  "a5 data symbols: provided by the guest 313" \
  "a5 data symbols: answered by the host as a function 345" \
  "a5 data symbols: answered by the host as a data object 0" \
  "a5 data symbols: answered by nothing 93" \
  "a5 data symbols: of the 93 trapped, 76 are declared GL traps and 17 are the implementation backlog" \
  "a5 data symbols: 818 name(s) classified, and the classes add up to 818 of 818"
do
  grep -qxF "$line" <<< "$out" || { echo "a5 data symbols: the census did not say: $line"; exit 1; }
done

# Every line the script prints about the alias family is asserted here, because a print nobody checks reads like
# coverage and is not (docs/DECISIONS.md entry 343): the first version of this row grepped two of the nine and let a
# mutation of the __errno line pass. The disposition is the part that must be exact; the library a host answers from is
# left free, since that is a fact about the host rather than about the shim.
# A row may assert what our code does and what kind of thing the host has, never that the host lacks something: the
# host is the one part of this tree nobody pins, and asserting an absence is what made this row pass here and fail on a
# runner whose glibc exports arc4random and strlcpy (docs/DECISIONS.md entry 344). So the disposition - which is ours -
# is asserted exactly, and the host clause is checked for its kind: a function if it answers at all.
alias_line() {
  name=$1
  disposition=$2
  line=$(grep -F "  $name: imported, " <<< "$out" | head -1)
  [ -n "$line" ] || { echo "a5 data symbols: the alias family did not report $name at all"; exit 1; }
  case "$line" in
    *"$disposition"*) ;;
    *) echo "a5 data symbols: $name is reported as: $line"; echo "a5 data symbols: and the row expects the disposition: $disposition"; exit 1 ;;
  esac
  case "$line" in
    *"the host has it as "*) case "$line" in *"as FUNC in "*) ;; *) echo "a5 data symbols: the host answers $name as something other than a function: $line"; exit 1 ;; esac ;;
    *"the host has no equivalent"*) ;;
    *"the host's spelling is "*) ;;
    *) echo "a5 data symbols: $name has a host clause this row does not know: $line"; exit 1 ;;
  esac
  echo "a5 data symbols: asserted $line"
}
alias_line __sF "implemented by the shim"
alias_line __errno "implemented by the shim"
alias_line arc4random "implemented by the shim"
alias_line arc4random_buf "implemented by the shim"
alias_line strlcpy "implemented by the shim"
alias_line strlcat "implemented by the shim"
alias_line __ctype_get_mb_cur_max "forwarded to the host"
alias_line __cxa_thread_atexit_impl "forwarded to the host"
grep -qxF "  arc4random_uniform: not imported by this population" <<< "$out" ||
  { echo "a5 data symbols: arc4random_uniform was not reported as absent from this population"; exit 1; }

echo "a5 data symbols: the A5 census is classified against the host's own tables, and no name it imports is answered as a data object"
