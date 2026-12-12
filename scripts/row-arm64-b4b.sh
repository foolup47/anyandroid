#!/usr/bin/env bash
# Rung B4, second slice: conversions, compare, select, square root, the round-to-integral family, and the four rounding modes
# (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 169).
#
# Same shape as rungs B1 and B2: one blob of AArch64 code assembled once, run by the interpreter in
# crates/arm64 and by the oracle at the same addresses, every register and the condition flags compared case
# by case. Each case carries its result out of the FP register file with `fmov x0, d2` or `fmov w0, s2`, so
# the comparison is on the exact bits the operation produced rather than on a decimal rendering of them.
#
# The values are chosen for what a host's own arithmetic would get wrong: a signaling NaN against a quiet one
# with different payloads, the smallest denormal, negative zero, a division by zero, and a quotient whose last
# bit is the whole point. Every one of them is compared against the oracle, not against a constant.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b4b" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b4b
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b4b: no clang to assemble the fixture with"
  exit 1
fi

mkdir -p "$work/wheel"
if [ ! -d "$work/py/unicorn" ]; then
  python3 -m pip download --quiet --disable-pip-version-check --no-deps --dest "$work/wheel" unicorn==2.0.1.post1
  python3 -m pip install --quiet --disable-pip-version-check --no-index --find-links "$work/wheel" \
    --target "$work/py" unicorn==2.0.1.post1
fi
export PYTHONPATH="$work/py:${PYTHONPATH:-}"

wheel=$(ls "$work"/wheel/unicorn-*.whl 2>/dev/null | head -1)
if [ -n "$wheel" ]; then
  echo "arm64 b4b: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b4b: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b4b/cases.s -o "$work/cases.o"
python3 scripts/arm64-obj.py "$work/cases.o" "$work/cases.text" "$work/syms.txt"

echo "arm64 b4b: fixture $(wc -c < "$work/cases.text") bytes of .text, assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
python3 scripts/arm64-oracle.py "$work/cases.text" 0x0 "$work/syms.txt" > "$work/oracle.txt"
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b4b: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

required="cmp cvtzu fcvt frint scvtf sel sqrt ucvtf cvtz"
groups=$(grep '^case_' "$work/ours.txt" | awk '{print $1}' | cut -d_ -f2 | sort -u | tr '\n' ' ')
missing=""
for g in $required; do
  case " $groups " in *" $g "*) ;; *) missing="$missing $g" ;; esac
done
echo "arm64 b4b: $(grep -c '^case_' "$work/ours.txt") cases, groups covered: $groups($(echo $groups | wc -w) of $(echo $required | wc -w))"
if [ -n "$missing" ]; then
  echo "arm64 b4b: no case covers:$missing"
  exit 1
fi

if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b4b: every register and the flags equal to the oracle's, bit for bit"
else
  echo "arm64 b4b: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
