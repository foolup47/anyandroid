#!/usr/bin/env bash
# Rung B1, bundle B1a: the integer data-processing and branch groups, compared case by case against the
# oracle (docs/PLAN-M6.md section 4, docs/DECISIONS.md entries 164 and 165).
#
# The fixture is one blob of AArch64 code, assembled once. The oracle is Unicorn, which is QEMU's CPU core as a
# library, and the interpreter in crates/arm64 runs the same blob at the same addresses, so the two sides differ
# only in who executes the instructions. A case that traps in the interpreter fails the row even when the oracle
# would have produced the same registers, because a trap means the group is not covered.
#
# Coverage is a list of groups and not a case count: a case is named `case_<group>_<what>`, the row collects the
# group of every case it ran, prints them with an `(n of m)`, and fails when a group in the list has no case.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 b1a" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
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

# The oracle, installed into the cold-run directory so a cold gate removes it with the other fetched inputs.
# The wheel is downloaded first and its digest printed, because the oracle comes from PyPI at run time and its
# identity is not a function of this tree: the log has to say which bytes judged the tests, not which version
# string was asked for. This is a print, not a check: a hash mismatch does not fail the row yet
# (docs/DECISIONS.md entry 165).
mkdir -p "$work/wheel"
if [ ! -d "$work/py/unicorn" ]; then
  python3 -m pip download --quiet --disable-pip-version-check --no-deps --dest "$work/wheel" unicorn==2.0.1.post1
  python3 -m pip install --quiet --disable-pip-version-check --no-index --find-links "$work/wheel" \
    --target "$work/py" unicorn==2.0.1.post1
fi
export PYTHONPATH="$work/py:${PYTHONPATH:-}"

wheel=$(ls "$work"/wheel/unicorn-*.whl 2>/dev/null | head -1)
if [ -n "$wheel" ]; then
  echo "arm64 b1a: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from $(basename "$wheel") sha256 $(sha256sum "$wheel" | cut -d' ' -f1)"
else
  echo "arm64 b1a: oracle unicorn $(python3 -c 'import unicorn; print(unicorn.__version__)') from an install this run did not fetch"
fi

"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/b1a/cases.s -o "$work/cases.o"
python3 scripts/arm64-obj.py "$work/cases.o" "$work/cases.text" "$work/syms.txt"

echo "arm64 b1a: fixture $(wc -c < "$work/cases.text") bytes of .text, assembled by $("$cc" --version | head -1 | grep -o 'clang version [0-9]*')"
python3 scripts/arm64-oracle.py "$work/cases.text" 0x0 "$work/syms.txt" > "$work/oracle.txt"
cargo run -q -p anyandroid-arm64 --example run -- "$work/cases.text" 0x0 "$work/syms.txt" > "$work/ours.txt"

if grep -q TRAP "$work/ours.txt"; then
  echo "arm64 b1a: a case trapped in the interpreter, so its group is not covered:"
  grep TRAP "$work/ours.txt"
  exit 1
fi

required="bitfield branch dpimm dpreg fp fp32 ldstimm ldstlit ldstpair ldstreg simd smc"
groups=$(grep '^case_' "$work/ours.txt" | awk '{print $1}' | cut -d_ -f2 | sort -u | tr '\n' ' ')
missing=""
for g in $required; do
  case " $groups " in *" $g "*) ;; *) missing="$missing $g" ;; esac
done
echo "arm64 b1a: $(grep -c '^case_' "$work/ours.txt") cases, groups covered: $groups($(echo $groups | wc -w) of $(echo $required | wc -w))"
if [ -n "$missing" ]; then
  echo "arm64 b1a: no case covers:$missing"
  exit 1
fi

# Each case declares the columns it writes, and only those are compared, so a column a case does not write is
# not compared at all rather than compared as whatever the runner left there (docs/DECISIONS.md entry 248).
python3 scripts/case-columns.py fixtures/arm64/b1a/cases.s "$work/oracle.txt" "$work/ours.txt"

# The sentence that used to stand here was a fixed string that claimed more than the run did; the counters line
# printed by case-columns.py above is the row's statement now (docs/DECISIONS.md entry 251).
if diff -u "$work/oracle.txt" "$work/ours.txt" > "$work/diff.txt"; then
  :
else
  echo "arm64 b1a: the interpreter and the oracle disagree:"
  head -20 "$work/diff.txt"
  exit 1
fi
