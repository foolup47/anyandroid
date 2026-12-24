#!/usr/bin/env bash
# Print the export table of a PE image, and whether three specific names are in it, with the tool it was read by.
#
# Why this exists: the shim build asks an import library whether three C names are present, and a Windows run reported
# `wcslcpy: not in the .lib` and `wcslcat: not in the .lib` while `strlcpy`, from the same C file by the same route, was
# found. That leaves two explanations that want opposite fixes - the image really lacks the two names, or the check reads an
# artefact that cannot hold them - and the export table of the DLL that was actually produced answers it in one line
# (docs/DECISIONS.md entry 759). The row that builds the shim prints this at the point it decides, so the next Windows run
# carries the answer instead of the question.
#
# usage: scripts/shim-export-table.sh <dll> [name...]
set -Eeuo pipefail
dll=${1:-}
shift || true
names=${*:-strlcpy wcslcpy wcslcat}
if [ -z "$dll" ] || [ ! -f "$dll" ]; then
  echo "shim export table: no image at ${dll:-<none named>}, so nothing was read"
  exit 2
fi
tool=""
table=""
if command -v dumpbin >/dev/null 2>&1; then
  tool=dumpbin
  table=$(MSYS2_ARG_CONV_EXCL='*' dumpbin //exports "$dll" 2>/dev/null || true)
elif command -v llvm-objdump >/dev/null 2>&1; then
  tool=llvm-objdump
  table=$(llvm-objdump -p "$dll" 2>/dev/null || true)
elif command -v objdump >/dev/null 2>&1; then
  tool=objdump
  table=$(objdump -p "$dll" 2>/dev/null || true)
else
  echo "shim export table: no dumpbin, llvm-objdump or objdump on PATH, so the image's export table was not read"
  exit 3
fi
# The region each tool prints, so the table is bounded rather than the whole image dump. dumpbin's output is the table.
region=$(printf '%s\n' "$table" | sed -n '/Export Table\|Export Address Table/,/^[[:space:]]*$/p')
if [ -z "$region" ]; then
  echo "shim export table: $tool printed no export region for $dll, so this image has no table to read or the tool cannot read it"
  exit 4
fi
echo "shim export table: read with $tool from $dll, $(printf '%s\n' "$region" | grep -c '' ) line(s) of table"
# The names are looked for as whole words in the table, the same way the .lib check asks its question, so the two answers are
# comparable: a name the table has and the .lib check says it does not is the check's defect, not the image's.
for name in $names; do
  if grep -qw "$name" <<<"$region"; then
    echo "shim export table:   $name: in the table"
  else
    echo "shim export table:   $name: not in the table"
  fi
done
printf '%s\n' "$region" | head -60 | sed 's/^/shim export table:   /'
