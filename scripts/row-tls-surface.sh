#!/usr/bin/env bash
# How much thread-local storage an object uses, and in what form - asserted, not printed (docs/DECISIONS.md entry 579).
#
# The platform does not keep a user-written %fs base across a context switch on Windows (entries 575 and 577), so a
# guest's TLS access has to go through a base the runtime controls, and whether that is a loader pass or a documented
# limit depends on the surface. Entry 577 measured it once, by hand: 20393 FS-relative operands, one offset, no
# register-setting instruction. A number nothing re-runs rots, and this is the number the next stage's shape rests on,
# so this row asserts it rather than printing it.
#
# Usage: bash scripts/row-tls-surface.sh [object]
#
# The normal route is no argument: the row fetches the pinned APK from the cache and verifies the object's sha256 after
# fetching, so its numbers come from the pinned object. An argument is for a caller that has an object in hand. There is no
# default path, because the one this row used to carry was a path nothing in the tree writes (docs/DECISIONS.md entry 633).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
object=${1:-}
# An argument that names nothing fails rather than falling back: the fallback is for a run that names no object at all, and
# an argument the row ignores is decoration (docs/DECISIONS.md entry 632).
if [ $# -ge 1 ] && [ ! -f "$object" ]; then
  echo "tls surface: FAILED: the object named on the command line ($object) does not exist, and a named object that is not there is not the same as none named"
  exit 1
fi

# What the pinned object measures (docs/DECISIONS.md entries 577 and 579). A change in any of these is a change in the
# surface the runtime has to virtualise, and the gate says so instead of a reader trusting an entry.
expected_operands=20393
expected_offsets=1
expected_offset='%fs:0x28'
expected_written=0
expected_register_instructions=0
expected_functions=4618

# Where the object comes from in CI: the luanti value row, which runs earlier in the same job, caches the pinned APK at
# this path and extracts the object from it. This row reads that cache rather than fetching anything of its own, so a job
# that has the APK supplies the object and a job that does not gets a declared skip (docs/DECISIONS.md entry 580).
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
object_sha=23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2
object_size=20555728
cache=${A5_CACHE:-$HOME/.cache/a5}
work=$(mktemp -d -t tls-surface.XXXXXX)
trap 'rm -rf "$work"' EXIT
supplied="the object at $object"
# An argument that names nothing fails: the fallback is for a run that names no object at all, and an argument the row
# ignores is decoration (docs/DECISIONS.md entry 632).
if [ -n "$object" ] && [ ! -f "$object" ]; then
  echo "tls surface: FAILED: the object named on the command line ($object) does not exist, and a named object that is not there is not the same as none named"
  exit 1
fi
if [ -z "$object" ]; then
  echo "tls surface: no object named, so the pinned APK is fetched from the cache and the object it carries is measured - the normal route for this row"
  apk=$cache/net.minetest.minetest_5180001.apk
  if [ ! -f "$apk" ] || [ "$(sha256sum "$apk" | cut -d' ' -f1)" != "$apk_sha" ]; then
    if [ -f target/fetch-failed ]; then
      echo "tls surface: skipped unexpectedly: a fetch of the pinned object was attempted on this host and failed, so its absence is a failure rather than a host fact. The fetch said: $(head -1 target/fetch-failed)"
      exit 0
    fi
    echo "tls surface: skipped, neither $object nor the pinned APK at $apk is there, and this row fetches nothing of its own, so it has nothing to measure"
    exit 0
  fi
  if ! command -v python3 >/dev/null 2>&1; then
    echo "tls surface: skipped, the pinned APK is cached but python3 is not on this host, so the object cannot be extracted here"
    exit 0
  fi
  python3 - "$apk" "$work" <<'INNER' || exit 1
import sys, zipfile
apk, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as archive:
    archive.extract("lib/x86_64/libluanti.so", out)
INNER
  object=$work/lib/x86_64/libluanti.so
  supplied="the object extracted from the pinned APK at $apk, because $supplied is not there"
  [ "$(stat -c%s "$object")" = "$object_size" ] || { echo "tls surface: FAILED: the extracted object is $(stat -c%s "$object") bytes, the pin says $object_size"; exit 1; }
  [ "$(sha256sum "$object" | cut -d' ' -f1)" = "$object_sha" ] || { echo "tls surface: FAILED: the extracted object does not match its pin"; exit 1; }
fi
# A tool that is present and a tool that can run are different facts. This row chose its disassembler by `command -v` and then
# ran it with its error thrown away, so a binary that is on PATH and cannot start - a toolchain unpacked under a prefix whose
# loader path is not set - produced an empty disassembly and a sentence saying the host has no disassembler, which is a
# different fact from the one measured (docs/DECISIONS.md entry 896).
. "$(dirname "$0")/tool-runs.sh"
disassembler=""
present_but_dead=""
for candidate in objdump llvm-objdump; do
  command -v "$candidate" >/dev/null 2>&1 || continue
  if tool_runs "$candidate" --version; then disassembler=$candidate; break; fi
  present_but_dead="${present_but_dead:+$present_but_dead; }$candidate is on this host and cannot run: $(tool_why_not "$candidate" --version)"
done
if [ -z "$disassembler" ]; then
  if [ -n "$present_but_dead" ]; then
    echo "tls surface: skipped, no disassembler could run on this host: $present_but_dead"
  else
    echo "tls surface: skipped, neither objdump nor llvm-objdump is on this host, so the object cannot be disassembled here"
  fi
  exit 0
fi

dis=$(mktemp -t tls-surface.XXXXXX)
trap 'rm -f "$dis"; rm -rf "$work"' EXIT
"$disassembler" -d --no-show-raw-insn "$object" > "$dis" 2>/dev/null
work=$dis

failures=0
fail() { echo "tls surface: FAILED: $1"; failures=$((failures + 1)); }

operands=$(grep -c '%fs:' "$work" || true)
offsets=$(grep -o '%fs:0x[0-9a-f]*' "$work" | sort -u | wc -l)
only_offset=$(grep -o '%fs:0x[0-9a-f]*' "$work" | sort | uniq -c | sort -rn | awk 'NR==1 {print $2}')
written=$(grep -c ',%fs:' "$work" || true)
register_instructions=$(grep -cE 'wrfsbase|wrfsgsbase|rdfsbase|rdgsbase' "$work" || true)
functions=$(awk '/^[0-9a-f]+ <.*>:/{fn=$0} /%fs:/{count[fn]++} END{print length(count)}' "$work")

echo "tls surface: $supplied, by $disassembler"
echo "tls surface: FS-relative operands: $operands (the pin says $expected_operands)"
echo "tls surface: distinct offsets: $offsets (the pin says $expected_offsets), the heaviest is $only_offset (the pin says $expected_offset)"
echo "tls surface: operands written rather than read: $written (the pin says $expected_written)"
echo "tls surface: instructions that set the register itself: $register_instructions (the pin says $expected_register_instructions)"
echo "tls surface: functions containing at least one FS-relative operand: $functions (the pin says $expected_functions)"

[ "$operands" = "$expected_operands" ] || fail "the operand count is $operands and the pin says $expected_operands, so the object's TLS surface has changed"
[ "$offsets" = "$expected_offsets" ] || fail "there are $offsets distinct offsets and the pin says $expected_offsets, so this object now has thread-locals beyond the stack guard"
[ "$only_offset" = "$expected_offset" ] || fail "the heaviest offset is $only_offset and the pin says $expected_offset"
[ "$written" = "$expected_written" ] || fail "$written operand(s) are written rather than read, and the pin says $expected_written"
[ "$register_instructions" = "$expected_register_instructions" ] || fail "$register_instructions instruction(s) set or read the base register, and the pin says $expected_register_instructions"
[ "$functions" = "$expected_functions" ] || fail "$functions function(s) hold an FS-relative operand and the pin says $expected_functions"

if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "tls surface: the object's whole TLS surface is the stack guard, at $operands site(s) in $functions function(s), which is the count the canary patch already rewrites"
