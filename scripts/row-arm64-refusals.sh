#!/usr/bin/env bash
# What the ARM64 layer implements and what it refuses, measured without asking the decoder to classify itself
# (docs/DECISIONS.md entry 174).
#
# Three checks, each with a different source of truth:
#
#   1. Positive. Every instruction word in every rung fixture's disassembly must execute. The fixtures are what
#      the oracle rows compare, so a word that stops executing there is a word that stopped being covered.
#      This is derived from the fixtures, not from a copy of the decoder's masks.
#   2. Negative. Every word in fixtures/arm64/refusals/unsupported.s must be refused. The classification there
#      is the assembler's: the file is written as source, one instruction per family, and says in its own
#      comment which families this layer does not implement.
#   3. Collisions. fixtures/arm64/refusals/collisions.s carries the three decode collisions this layer has
#      had, each as a case whose result differs between the right and the wrong interpretation, compared
#      against the oracle exactly like a rung fixture.
#
# The B3 census words that are neither in a fixture nor in the unsupported list are reported as a count and
# the families they belong to, and are not asserted either way: absence from the fixtures is not evidence
# that a word should trap, since the same implemented operation appears with other registers and immediates.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
require_linux "arm64 refusals" "builds an AArch64 fixture with the host assembler and linker and reads the object it produced"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-refusals
mkdir -p "$work"

cc=""
for c in clang clang-14 clang-15 clang-16 clang-17; do
  if command -v "$c" >/dev/null 2>&1; then cc=$c; break; fi
done
[ -n "$cc" ] || { echo "arm64 refusals: no clang to assemble with"; exit 1; }

# The oracle, for the collision cases only.
mkdir -p "$work/wheel"
if [ ! -d "$work/py/unicorn" ]; then
  python3 -m pip download --quiet --disable-pip-version-check --no-deps --dest "$work/wheel" unicorn==2.0.1.post1
  python3 -m pip install --quiet --disable-pip-version-check --no-index --find-links "$work/wheel" \
    --target "$work/py" unicorn==2.0.1.post1
fi
export PYTHONPATH="$work/py:${PYTHONPATH:-}"
. scripts/llvm-tool.sh
objdump=$(llvm_tool llvm-objdump) || exit 1

# The words of one assembled file, from its disassembly, with data lines separated out. A fixture carries data in .text
# as well as code (`.space`, `.asciz`, literal pools), and the disassembly is what separates the two.
#
# The guard that matters is the one this row lacked: if the disassembly carries no instruction line at all, the row must
# say so rather than hand the census an empty set and call it a clean run of a shorter row - which is what happened on
# the runner (docs/DECISIONS.md entry 299). Reading .text directly instead is the better source, and it is not done
# here: the fixtures put data in .text on purpose, so a raw read counts data as encodings the layer must execute, and
# moving that data out is a change to the fixtures rather than to this row.
words_of() {
  local obj=$1 out=$2
  local script=$work/words.py
  # Written every call rather than cached: a cached copy made an edited script look like an unchanged row.
  if true; then
    cat > "$script" <<'WORDS'
import re, sys

obj, out = sys.argv[1], sys.argv[2]
pat = re.compile(r"\s+([0-9a-f]+):\s+((?:[0-9a-f]{2} ){4})\s*(\S+)?")
words, data, bare = [], 0, 0
for line in sys.stdin:
    m = pat.match(line)
    if not m:
        continue
    mnemonic = m.group(3)
    if not mnemonic:
        bare += 1
        continue
    if mnemonic.startswith("."):
        data += 1
        continue
    words.append("0x" + "".join(reversed(m.group(2).split())))
if bare:
    sys.exit("arm64 refusals: %s: %d line(s) in the disassembly carried no mnemonic" % (obj, bare))
if not words:
    sys.exit("arm64 refusals: %s: the disassembly carried no instruction line at all, so this row would compare an "
             "empty set and call it clean" % obj)
open(out, "w").write("\n".join(words) + "\n")
print("arm64 refusals: %s: %d instructions, %d data words skipped"
      % (obj.rsplit("/", 1)[-1], len(words), data))
WORDS
  fi
  # The script is a file rather than a heredoc on the python command line: a heredoc takes stdin, and stdin here is
  # the disassembly.
  "$objdump" -d "$obj" | python3 "$script" "$obj" "$out"
}

cargo build --quiet --release -p anyandroid-arm64 --example census

# 1. Positive: every word of every rung fixture executes.
: > "$work/fixture-words.txt"
for fixture in fixtures/arm64/*/cases.s; do
  name=$(basename "$(dirname "$fixture")")
  "$cc" --target=aarch64-linux-gnu -march=armv8.2-a -c "$fixture" -o "$work/$name.o"
  words_of "$work/$name.o" "$work/$name.words"
  cat "$work/$name.words" >> "$work/fixture-words.txt"
done
sort -u "$work/fixture-words.txt" -o "$work/fixture-words.txt"
# An input that silently became empty must not reach the census as a normal empty case: this row already failed once
# in a way that looked like a clean run of a shorter row (docs/DECISIONS.md entry 299).
[ -s "$work/fixture-words.txt" ] || { echo "arm64 refusals: the fixtures produced no words at all"; exit 1; }
./target/release/examples/census "$work/fixture-words.txt" > "$work/fixture-census.txt"
total=$(wc -l < "$work/fixture-words.txt")
ran=$(grep -c '^EXECUTED' "$work/fixture-census.txt" || true)
echo "arm64 refusals: $total distinct words in the rung fixtures, $ran executed"
# One word in the fixtures is refused on purpose: the `svc #0` that ends a fixture's `_start` is the program
# exit, which no case runs and which the system-call rung owns. It is named here rather than skipped, so a
# second refused word fails the row and so does `svc` quietly starting to execute.
declared="0xd4000001"
other=$(grep -v '^EXECUTED' "$work/fixture-census.txt" | grep -v " $declared " || true)
if [ -n "$other" ]; then
  echo "arm64 refusals: a fixture word does not execute, so the rung that uses it is not covered:"
  printf '%s\n' "$other" | head -10
  exit 1
fi
if ! grep -q "REFUSED $declared " "$work/fixture-census.txt"; then
  echo "arm64 refusals: the declared exception $declared (svc, the fixture exit) is no longer refused, so this"
  echo "arm64 refusals: row's declaration is stale and the exit path now runs:"
  grep " $declared " "$work/fixture-census.txt"
  exit 1
fi

# 2. Negative: every word of the unsupported list is refused.
"$cc" --target=aarch64-linux-gnu -c fixtures/arm64/refusals/unsupported.s -o "$work/unsupported.o"
words_of "$work/unsupported.o" "$work/unsupported.words"
./target/release/examples/census "$work/unsupported.words" > "$work/unsupported-census.txt"
total=$(wc -l < "$work/unsupported.words")
refused=$(grep -c '^REFUSED' "$work/unsupported-census.txt" || true)
echo "arm64 refusals: $total words in the unsupported list, $refused refused"
if [ "$refused" -ne "$total" ]; then
  echo "arm64 refusals: a word written as unsupported executed, so the decoder claims a family nobody tested:"
  grep -v '^REFUSED' "$work/unsupported-census.txt" | head -10
  exit 1
fi

# 3. The collisions, against the oracle.
"$cc" --target=aarch64-linux-gnu -c fixtures/arm64/refusals/collisions.s -o "$work/collisions.o"
python3 scripts/arm64-obj.py "$work/collisions.o" "$work/collisions.text" "$work/collisions.syms"
python3 scripts/arm64-oracle.py "$work/collisions.text" 0x0 "$work/collisions.syms" > "$work/collisions-oracle.txt"
cargo run -q -p anyandroid-arm64 --example run -- "$work/collisions.text" 0x0 "$work/collisions.syms" > "$work/collisions-ours.txt"
if grep -q TRAP "$work/collisions-ours.txt"; then
  echo "arm64 refusals: a collision case trapped:"
  grep TRAP "$work/collisions-ours.txt"
  exit 1
fi
if diff -u "$work/collisions-oracle.txt" "$work/collisions-ours.txt" > "$work/collisions-diff.txt"; then
  echo "arm64 refusals: $(grep -c '^case_' "$work/collisions-ours.txt") collision cases, equal to the oracle's"
else
  echo "arm64 refusals: a collision came back, the interpreter and the oracle disagree:"
  head -12 "$work/collisions-diff.txt"
  exit 1
fi

# The B3 census, reported and not asserted.
if [ -f fixtures/arm64/b3/words.txt ]; then
  ./target/release/examples/census fixtures/arm64/b3/words.txt > "$work/b3-census.txt"
  python3 - "$work/fixture-words.txt" "$work/unsupported.words" "$work/b3-census.txt" <<'PY'
import sys
known = set()
for path in sys.argv[1:3]:
    for line in open(path):
        known.add(line.split()[0])
ran = refused = 0
families = {}
for line in open(sys.argv[3]):
    cls, word, mnemonic = line.split(None, 2)
    if word in known:
        continue
    if cls == "EXECUTED":
        ran += 1
    elif cls == "REFUSED":
        refused += 1
    families[mnemonic.strip()] = families.get(mnemonic.strip(), 0) + 1
print(f"arm64 refusals: B3 census, {ran} words execute and {refused} are refused outside every list here "
      f"(reported, not asserted)")
top = sorted(families.items(), key=lambda kv: -kv[1])[:8]
print("arm64 refusals: the families those words belong to: " + ", ".join(f"{k} {v}" for k, v in top))
PY
fi
