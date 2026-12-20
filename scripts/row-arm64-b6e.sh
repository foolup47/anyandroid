#!/usr/bin/env bash
# Rung B6, fifth slice: the classic TLS general-dynamic pair and __tls_get_addr, written out
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 183).
#
# Entry 182 recorded that this clang emits a TLS descriptor for the global-dynamic model on aarch64 and rejects
# -mtls-dialect=trad, so the classic `adrp/add :tlsgd:` plus `bl __tls_get_addr` pair cannot be produced by the
# compiler here. This row exercises that pair anyway, from assembly we wrote, and says so: the fixture is the
# ABI's sequence, not compiler output.
#
# The resolver is the harness's: when the program counter reaches the address the call was relocated to, the
# harness reads the two-word index the guest built (module id, offset), checks the module, and answers with this
# thread's block plus the offset. No loader ran and there is no module table outside the harness.
#
# The expected results are written out in this row as arithmetic on the seed, not taken from either runner, so a
# wrong answer from both would still fail: the fixture stores the seed at the resolved address, reads it back,
# and adds one, and the variable must hold the seed at offset 0x18 of the thread's block.
#
# The fixture is committed as bytes as well as source, with a digest over each file (docs/DECISIONS.md entries 589-592 and
# 607). The bytes are the text with its call to the resolver relocated, so the extractor named here is
# scripts/arm64-tlsgd.py at the same resolver address the committed bytes were built with, and the golden is the oracle's
# output for three seeds in order - named here rather than living only on a command line nothing re-runs.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b6e
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
assembled=0
if [ -n "$cc" ]; then assembled=1; fi

. scripts/arm64-fixture.sh
fixture=fixtures/arm64/b6e/prebuilt
if ! pins_line=$(fixture_pins "$fixture"); then
  echo "arm64 b6e: $pins_line"
  exit 1
fi
echo "arm64 b6e: the committed fixture: $pins_line"
fixture_stage "$fixture" "$work"
if [ "$assembled" -eq 1 ]; then
  FIXTURE_OBJ_SCRIPT=scripts/arm64-tlsgd.py
  FIXTURE_OBJ_ARGS=(0x3000)
  FIXTURE_ORACLE_SCRIPT=scripts/arm64-b6e-tlsgd.py
  FIXTURE_ORACLE_RUNS=(7 11 100)
  if ! provenance=$(fixture_provenance "$fixture" "$work" "$cc" fixtures/arm64/b6e/tlsgd.s); then
    echo "arm64 b6e: $provenance"
    exit 1
  fi
  printf '%s\n' "$provenance" | sed 's/^/arm64 b6e: /'
  calls=$(grep -c 'call to resolver' "$work/extract.txt" || true)
  echo "arm64 b6e: $calls call to __tls_get_addr relocated, $(wc -c < "$work/cases.text") bytes of code"
  if [ "$calls" -ne 1 ]; then
    echo "arm64 b6e: expected one call to the resolver, saw $calls"
    exit 1
  fi
else
  echo "arm64 b6e: assembled .text against the committed bytes: NOT RUN, this host has no AArch64 assembler"
  echo "arm64 b6e: live oracle against the committed golden: NOT RUN, this host has no AArch64 assembler and no oracle"
  echo "arm64 b6e: the call to __tls_get_addr: NOT RUN, it is a relocation in the object the assembler produced"
fi

# The interpreter's output is written fresh each run: the golden beside the bytes is three lines, so a file left over
# from an earlier run would be compared against it and the row would fail for the wrong reason.
: > "$work/ours.txt"
status=0
for seed in 7 11 100; do
  cargo run -q -p anyandroid-arm64 --example tlsgd -- "$work/cases.text" 0x0 "$work/syms.txt" "$seed" >> "$work/ours.txt"
  want_ret=$(printf '%016x' $((seed + 1)))
  want_var=$(printf '%016x' "$seed")
  line=$(grep "^probe seed $seed " "$work/ours.txt" || true)
  case "$line" in
    *"offset 0x18"*) ;;
    *) echo "arm64 b6e: seed $seed resolved an offset other than 0x18: $line"; status=1 ;;
  esac
  case "$line" in
    *"ret $want_ret"*) ;;
    *) echo "arm64 b6e: seed $seed returned something other than $want_ret: $line"; status=1 ;;
  esac
  case "$line" in
    *"var $want_var"*) ;;
    *) echo "arm64 b6e: seed $seed left something other than $want_var in its variable: $line"; status=1 ;;
  esac
  echo "arm64 b6e: seed $seed returned $want_ret and left $want_var, which is the seed plus one and the seed"
done
if [ "$status" -ne 0 ]; then
  exit 1
fi

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b6e: the interpreter trapped:"
  grep TRAP "$work/ours.txt"
  exit 1
fi
if [ ! -s "$work/ours.txt" ]; then
  echo "arm64 b6e: the interpreter produced no result lines, so no seed was compared"
  exit 1
fi

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b6e: assertions - interpreter against the committed golden: RAN and agreed, every seed's return value, offset and variable"
else
  echo "arm64 b6e: assertions - interpreter against the committed golden: RAN and DISAGREED, and the diff follows"
  head -20 "$work/diff.txt"
  exit 1
fi
