#!/usr/bin/env bash
# How much thread-local storage an object actually uses, and in what form (docs/DECISIONS.md entry 577).
#
# The platform does not keep a user-written %fs base across a context switch on Windows, measured at 1983 of 2000
# handoffs with no Sleep anywhere (entries 575 and 577), so a guest's TLS access cannot go through the hardware register.
# Whether that is a loader pass or a documented limit depends on how big the surface is and what shape it has, and that
# is a number about the object, not an opinion about it: this script counts it.
#
# Usage: bash scripts/row-tls-surface.sh [object]
set -u
object=${1:-target/android-object/libluanti.so}
if [ ! -f "$object" ]; then
  echo "tls surface: $object is not there, so there is nothing to measure" >&2
  exit 1
fi
if ! command -v objdump >/dev/null 2>&1; then
  echo "tls surface: objdump is not on this host, so the object cannot be disassembled here" >&2
  exit 1
fi

work=$(mktemp -t tls-surface.XXXXXX)
trap 'rm -f "$work"' EXIT
objdump -d --no-show-raw-insn "$object" > "$work" 2>/dev/null

total=$(grep -c '%fs:' "$work" || true)
if [ "$total" -eq 0 ]; then
  echo "tls surface: the object has no FS-relative operand at all"
  exit 0
fi
echo "tls surface: $object"
echo "tls surface: FS-relative operands: $total"
echo "tls surface: distinct offsets:"
grep -o '%fs:0x[0-9a-f]*' "$work" | sort | uniq -c | sort -rn | sed 's/^/tls surface:   /'
echo "tls surface: writes to the base register or an FS-relative store:"
writes=$(grep -c ',%fs:' "$work" || true)
echo "tls surface:   $writes operand(s) written rather than read"
echo "tls surface: instructions that set the register itself:"
for name in wrfsbase wrfsgsbase rdfsbase rdgsbase; do
  echo "tls surface:   $name: $(grep -c "$name" "$work" || true)"
done
functions=$(awk '/^[0-9a-f]+ <.*>:/{fn=$0} /%fs:/{count[fn]++} END{print length(count)}' "$work")
echo "tls surface: functions containing at least one FS-relative operand: $functions"
echo "tls surface: the five functions with the most:"
awk '/^[0-9a-f]+ <.*>:/{fn=$0} /%fs:/{count[fn]++} END{for (f in count) print count[f], f}' "$work" | sort -rn | head -5 | sed 's/^/tls surface:   /'
