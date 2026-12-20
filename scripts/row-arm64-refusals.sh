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
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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
. scripts/arm64-oracle.sh
install_arm64_oracle "$work" "arm64 refusals"
export PYTHONPATH="$work/py:${PYTHONPATH:-}"
. scripts/llvm-tool.sh
objdump=$(llvm_tool llvm-objdump) || exit 1

# The words of one assembled file: every four bytes of .text that is not inside a declared data range. The fixture says
# which bytes are data with AA_DATA/AA_DATA_END (fixtures/arm64/data-ranges.inc), this reads the object's own symbol
# table to find those ranges, and the census gets the rest. No disassembly, no mnemonic, no directive: the row's input
# is the same on every host, which is what it was not while it asked objdump (docs/DECISIONS.md entry 300).
words_of() {
  local obj=$1 out=$2
  python3 "$work/words.py" "$obj" "$out"
}

cat > "$work/words.py" <<'WORDS'
import struct, sys

obj, out = sys.argv[1], sys.argv[2]
d = open(obj, "rb").read()
if d[:4] != b"\x7fELF" or d[4] != 2:
    sys.exit("arm64 refusals: %s is not a 64-bit ELF object" % obj)
endian = "<" if d[5] == 1 else ">"
e_shoff = struct.unpack_from(endian + "Q", d, 0x28)[0]
e_shentsize = struct.unpack_from(endian + "H", d, 0x3A)[0]
e_shnum = struct.unpack_from(endian + "H", d, 0x3C)[0]
e_shstrndx = struct.unpack_from(endian + "H", d, 0x3E)[0]
shstr_off = struct.unpack_from(endian + "Q", d, e_shoff + e_shstrndx * e_shentsize + 0x18)[0]
sections = {}
for i in range(e_shnum):
    base = e_shoff + i * e_shentsize
    name_off = struct.unpack_from(endian + "I", d, base)[0]
    off = struct.unpack_from(endian + "Q", d, base + 0x18)[0]
    size = struct.unpack_from(endian + "Q", d, base + 0x20)[0]
    end = d.index(b"\0", shstr_off + name_off)
    sections[d[shstr_off + name_off:end].decode()] = (i, off, size)
for need in (".text", ".symtab", ".strtab"):
    if need not in sections:
        sys.exit("arm64 refusals: %s has no %s section" % (obj, need))
text_index, text_off, text_size = sections[".text"]
if text_size == 0:
    sys.exit("arm64 refusals: %s has an empty .text section" % obj)

# The declared data ranges, paired by name.
_, sym_off, sym_size = sections[".symtab"]
_, str_off, str_size = sections[".strtab"]
begins, ends = {}, {}
for i in range(0, sym_size, 24):
    name_off, info, other, shndx, value, size = struct.unpack_from(endian + "IBBHQQ", d, sym_off + i)
    end = d.index(b"\0", str_off + name_off)
    name = d[str_off + name_off:end].decode()
    if name.startswith("__aa_data_begin_"):
        begins[name[len("__aa_data_begin_"):]] = (value, shndx)
    elif name.startswith("__aa_data_end_"):
        ends[name[len("__aa_data_end_"):]] = (value, shndx)

ranges = []
for name, (start, shndx) in sorted(begins.items()):
    if name not in ends:
        sys.exit("arm64 refusals: %s declares AA_DATA %s with no AA_DATA_END" % (obj, name))
    stop, end_shndx = ends[name]
    if shndx != text_index or end_shndx != text_index:
        sys.exit("arm64 refusals: %s: the data range %s is not inside .text" % (obj, name))
    if stop <= start:
        sys.exit("arm64 refusals: %s: the data range %s ends at or before it begins" % (obj, name))
    if stop > text_size:
        sys.exit("arm64 refusals: %s: the data range %s runs past .text" % (obj, name))
    ranges.append((start, stop, name))
for name in sorted(set(ends) - set(begins)):
    sys.exit("arm64 refusals: %s declares AA_DATA_END %s with no AA_DATA" % (obj, name))
ranges.sort()
for i in range(1, len(ranges)):
    if ranges[i][0] < ranges[i - 1][1]:
        sys.exit("arm64 refusals: %s: the data ranges %s and %s overlap"
                 % (obj, ranges[i - 1][2], ranges[i][2]))

data_bytes = sum(stop - start for start, stop, _ in ranges)
if (text_size - data_bytes) % 4:
    sys.exit("arm64 refusals: %s: .text is %d bytes and the declared data is %d, which leaves %d bytes that are not a "
             "whole number of words" % (obj, text_size, data_bytes, text_size - data_bytes))
words = []
cursor = 0
for start, stop, _name in ranges + [(text_size, text_size, None)]:
    for at in range(cursor, start, 4):
        words.append("0x%08x" % struct.unpack_from(endian + "I", d, text_off + at)[0])
    cursor = stop
if not words:
    sys.exit("arm64 refusals: %s: every byte of .text is inside a declared data range, so there is nothing to measure"
             % obj)
open(out, "w").write("\n".join(words) + "\n")
print("arm64 refusals: %s: .text %d bytes, %d data range(s) totalling %d bytes, %d words handed to the census"
      % (obj.rsplit("/", 1)[-1], text_size, len(ranges), data_bytes, len(words)))

WORDS

cargo build --quiet --release -p anyandroid-arm64 --example census

# 1. Positive: every word of every rung fixture executes.
: > "$work/fixture-words.txt"
for fixture in fixtures/arm64/*/cases.s; do
  name=$(basename "$(dirname "$fixture")")
  "$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -march=armv8.2-a -I fixtures/arm64 -c "$fixture" -o "$work/$name.o"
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
"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/refusals/unsupported.s -o "$work/unsupported.o"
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
"$cc" --target=aarch64-linux-gnu -I fixtures/arm64 -c fixtures/arm64/refusals/collisions.s -o "$work/collisions.o"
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
