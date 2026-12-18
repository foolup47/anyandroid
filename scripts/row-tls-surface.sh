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
set -u
object=${1:-target/android-object/libluanti.so}

# What the pinned object measures (docs/DECISIONS.md entries 577 and 579). A change in any of these is a change in the
# surface the runtime has to virtualise, and the gate says so instead of a reader trusting an entry.
expected_operands=20393
expected_offsets=1
expected_offset='%fs:0x28'
expected_written=0
expected_register_instructions=0
expected_functions=4618

if [ ! -f "$object" ]; then
  echo "tls surface: skipped, the object $object is not there, so this row has nothing to measure"
  exit 0
fi
disassembler=""
for candidate in objdump llvm-objdump; do
  if command -v "$candidate" >/dev/null 2>&1; then disassembler=$candidate; break; fi
done
if [ -z "$disassembler" ]; then
  echo "tls surface: skipped, neither objdump nor llvm-objdump is on this host, so the object cannot be disassembled here"
  exit 0
fi

work=$(mktemp -t tls-surface.XXXXXX)
trap 'rm -f "$work"' EXIT
"$disassembler" -d --no-show-raw-insn "$object" > "$work" 2>/dev/null

failures=0
fail() { echo "tls surface: FAILED: $1"; failures=$((failures + 1)); }

operands=$(grep -c '%fs:' "$work" || true)
offsets=$(grep -o '%fs:0x[0-9a-f]*' "$work" | sort -u | wc -l)
only_offset=$(grep -o '%fs:0x[0-9a-f]*' "$work" | sort | uniq -c | sort -rn | awk 'NR==1 {print $2}')
written=$(grep -c ',%fs:' "$work" || true)
register_instructions=$(grep -cE 'wrfsbase|wrfsgsbase|rdfsbase|rdgsbase' "$work" || true)
functions=$(awk '/^[0-9a-f]+ <.*>:/{fn=$0} /%fs:/{count[fn]++} END{print length(count)}' "$work")

echo "tls surface: $object, by $disassembler"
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
