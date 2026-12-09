#!/usr/bin/env bash
# Rung B1, bundle B1a: the integer data-processing and branch groups, compared case by case against the
# oracle (docs/PLAN-M6.md section 4, docs/DECISIONS.md entry 164).
#
# The fixture is one blob of AArch64 code, assembled once. The oracle is Unicorn, which is QEMU's CPU core as a
# library, and the interpreter in crates/arm64 runs the same blob at the same addresses, so the two sides differ
# only in who executes the instructions. A case that traps in the interpreter fails the row even when the oracle
# would have produced the same registers, because a trap means the group is not covered.
set -euo pipefail
cd "$(dirname "$0")/.."
# This host keeps its LLVM in $HOME/llvm; CI installs clang and LLVM on the path instead.
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-b1a
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
if [ -z "$cc" ]; then
  echo "arm64 b1a: no clang to assemble the fixture with"
  exit 1
fi

"$cc" --target=aarch64-linux-gnu -c fixtures/arm64/b1a/cases.s -o "$work/cases.o"
python3 scripts/arm64-obj.py "$work/cases.o" "$work/cases.text" "$work/syms.txt"

# The oracle, installed into the cold-run directory so a cold gate removes it with the other fetched inputs.
if ! python3 -c 'import unicorn' >/dev/null 2>&1; then
  python3 -m pip install --quiet --disable-pip-version-check --target "$work/py" unicorn==2.0.1.post1
fi
export PYTHONPATH="$work/py:${PYTHONPATH:-}"

echo "arm64 b1a: fixture $(wc -c < "$work/cases.text") bytes of .text, assembled by $("$cc" --version | head -1)"
echo "arm64 b1a: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)')"

python3 scripts/arm64-oracle.py "$work/cases.text" 0x0 "$work/syms.txt" > "$work/oracle.txt"
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b1a: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

cases=$(grep -c '^case_' "$work/ours.txt")
if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  echo "arm64 b1a: $cases cases, every register and the flags equal to the oracle's"
else
  echo "arm64 b1a: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
