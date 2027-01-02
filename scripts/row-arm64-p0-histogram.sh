#!/usr/bin/env bash
# What P0 executes, form by form, measured on the executed instruction stream rather than on the object's bytes
# (docs/DECISIONS.md entry 694).
#
# Why this row exists: the object histogram ranks the object by how often a word appears in it, and entry 693 measured
# that ranking's worth - 79.431% of the object by word frequency is 9.30% of the instructions the P0 benchmark runs. The
# numbers that decide the next cuts are therefore about the benchmark, and nothing in the tree measured them. This row
# does, and it prints them on one line: the instruction count of one iteration, how many of those instructions the
# translator takes and how many it refuses, the distinct blocks the translated path is asked for, the forms ranked by
# executed instructions, and the share the top ten cover.
#
# What the row asserts is the method, not the numbers: every executed instruction is in exactly one form bucket, the two
# engines execute the same number of instructions, the top ten is the sum of the ten largest buckets and its percentage is
# recomputable from the two numbers it prints, and the word the pair's trap named is one the interpreter executes - the
# question entry 694 asks about the reference's authority, asked directly instead of inferred.
#
# The workload is the P0 case, as `row-arm64-translate-bench.sh` runs it: `mbedtls_des3_crypt_ecb` out of the pinned APK
# at 0x10b5890, with the same three zeroed scratch buffers and the same link-register stop.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-translate
mkdir -p "$work"
failures=0
fail() { echo "arm64 p0 histogram: FAILED: $1"; failures=$((failures + 1)); }

if [ ! -f "$work/image.bin" ]; then
  apk_rc=0
  bash scripts/a5-apk.sh > "$work/apk.txt" 2>&1 || apk_rc=$?
  if [ "$apk_rc" -eq 3 ]; then
    echo "arm64 p0 histogram: skipped unexpectedly: the pinned APK could not be fetched, which is an environment; the fetch trace from $work/apk.txt follows:"
    cat "$work/apk.txt"
    exit 0
  elif [ "$apk_rc" -ne 0 ]; then
    echo "arm64 p0 histogram: FAILED: the pinned APK came back as other bytes (exit $apk_rc); the fetch trace from $work/apk.txt follows:"
    cat "$work/apk.txt"
    exit 1
  fi
  apk=${A5_CACHE:-$HOME/.cache/a5}/net.minetest.minetest_5180001.apk
  python3 - "$apk" "$work" <<'PY'
import sys, zipfile
apk, work = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    data = z.read('lib/arm64-v8a/libluanti.so')
open(work + '/libluanti.so', 'wb').write(data)
PY
  python3 scripts/p0-image.py "$work/libluanti.so" "$work/image.bin" > "$work/image.txt" 2>&1 || {
    echo "arm64 p0 histogram: the image could not be built:"; tail -3 "$work/image.txt"; exit 1; }
fi

log="$work/histogram.log"
cargo build -q --release -p anyandroid-arm64 --example p0_histogram
if ! ./target/release/examples/p0_histogram "$work/image.bin" 0x10b5890 0x10 0x1380000 0x1381000 0x1382000 > "$log" 2>&1; then
  tail -5 "$log" | sed 's/^/arm64 p0 histogram: /'
  echo "arm64 p0 histogram: verdict - the run did not complete"
  exit 1
fi

field() { sed -n "s/^p0h $1 //p" "$log" | head -1; }
instructions=$(field instructions)
translated=$(field translated)
refused=$(field refused)
path_instructions=$(field translated_path_instructions)
block_executions=$(field block_executions)
path_translated=$(field path_translated)
path_fell_back=$(field path_fell_back)
distinct_blocks=$(field distinct_blocks)
forms_table=$(field forms_table)
forms_executed=$(field forms_executed)
top10_line=$(grep -m1 '^p0h top10 ' "$log" || true)
top10=$(awk '{print $3}' <<< "$top10_line")
top10_percent=$(awk '{print $4}' <<< "$top10_line")

for v in instructions translated refused path_instructions path_translated path_fell_back block_executions distinct_blocks forms_table forms_executed top10 top10_percent; do
  if [ -z "${!v:-}" ]; then
    fail "the run did not print $v, so the line below is not a measurement"
  fi
done
if [ "$failures" -ne 0 ]; then
  echo "arm64 p0 histogram: verdict - $failures check(s) failed"
  exit 1
fi

# 1. Every executed instruction is in exactly one bucket, and the two buckets are the whole path.
if [ $((translated + refused)) -ne "$instructions" ]; then
  fail "translated $translated plus refused $refused is not the $instructions instruction(s) the interpreter executed"
fi

# 2. The translated path runs the same instructions, in the same count. A histogram of a path the translator does not run
#    would be a measurement of the wrong thing, and this is the check that says which path it is.
if [ "$path_instructions" -ne "$instructions" ]; then
  fail "the interpreter executed $instructions instruction(s) and the translated path executed $path_instructions, so the two engines did not run the same path"
fi

# 3. The form buckets cover the stream, and the top ten is the ten largest of them.
forms_total=$(sed -n 's/^p0h form \([0-9]*\) .*/\1/p' "$log" | awk '{s += $1} END {print s + 0}')
if [ "$forms_total" -ne "$instructions" ]; then
  fail "the form buckets hold $forms_total instruction(s) and the interpreter executed $instructions, so a bucket is missing or double-counted"
fi
ten=$(sed -n 's/^p0h form \([0-9]*\) .*/\1/p' "$log" | sort -rn | head -10 | awk '{s += $1} END {print s + 0}')
if [ "$ten" -ne "$top10" ]; then
  fail "the printed top ten holds $top10 instruction(s) and the ten largest buckets hold $ten"
fi
recomputed_percent=$(awk -v t="$top10" -v n="$instructions" 'BEGIN { printf "%.3f", 100.0 * t / n }')
if [ "$recomputed_percent" != "$top10_percent" ]; then
  fail "the printed top-ten percentage $top10_percent is not $top10 of $instructions, which is $recomputed_percent"
fi

# 4. The translated path's own split is the stream's split: every instruction the translated path runs is either inside a
#    block or a fallback, and the two are the whole path. The relation this check used to hold, executions at most distinct
#    starts, stopped being true in 695: a start whose block ends at a refusal can be rebuilt, so one address can run more
#    than one block, and the honest invariant is the split rather than the ratio of the two.
if [ $((path_translated + path_fell_back)) -ne "$instructions" ]; then
  fail "the translated path ran $path_translated translated and $path_fell_back fallback instruction(s), which is not the $instructions the interpreter executed"
fi
if [ "$path_translated" -eq 0 ]; then
  fail "the translated path ran no instruction inside a block, so the split above measures the interpreter"
fi

# 5. The reference's authority, asked instead of inferred: the word the pair's trap named while the oracle executed it is
#    one the interpreter executes too. If this ever reds, the interpreter has lost a form the table covers, and the
#    interpreter stops being a reference for it (docs/DECISIONS.md entry 694).
word_log="$work/word.log"
./target/release/examples/p0_histogram --word 0xa9031d86 > "$word_log" 2>&1 || {
  fail "the single-word probe did not run"; cat "$word_log"; }
if ! grep -q '^p0h word 0xa9031d86 interpreter executed$' "$word_log"; then
  fail "the interpreter does not execute 0xa9031d86, the word the pair's trap named; it says: $(grep 'interpreter' "$word_log" | head -1)"
fi
if ! grep -q '^p0h word 0xa9031d86 form stp_x_off$' "$word_log"; then
  fail "0xa9031d86 is not named stp_x_off by the table; it says: $(grep ' form ' "$word_log" | head -1)"
fi

# The mnemonic beside every refused word, disassembled from the row's own words rather than transcribed. Entry 694's
# section 3 gave one of these as `and w8, w8, w9, lsl #2` for the word 0x0a090108, which is plain `and w8, w8, w9` - the
# transcription was of a different word - so the mnemonic is printed here, beside the word and the count it belongs to,
# and an entry quotes this line instead of assembling one (docs/DECISIONS.md entry 695 corrects 694 by name).
# The disassembler, by the same search the sweep row got for clang: a host without the one name the first version asked
# for printed the words with no mnemonics at all, which meant an entry's quoted block was one that host could not produce.
mc=""
for candidate in llvm-mc-14 llvm-mc-15 llvm-mc-16 llvm-mc-17 llvm-mc; do
  if command -v "$candidate" >/dev/null 2>&1; then mc=$candidate; break; fi
done
if [ -z "$mc" ] && [ -x "$HOME/llvm/usr/bin/llvm-mc" ]; then
  mc="$HOME/llvm/usr/bin/llvm-mc"
  export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
fi
if [ -n "$mc" ]; then
  sed -n 's/^p0h refusal \([0-9]*\) \(0x[0-9a-f]*\) \(.*\)/\1 \2 \3/p' "$log" > "$work/refused.txt"
  if [ -s "$work/refused.txt" ]; then
    : > "$work/refused.bytes"
    while read -r _ word _rest; do
      v=$((word))
      printf '0x%02x 0x%02x 0x%02x 0x%02x\n' $((v & 0xff)) $(((v >> 8) & 0xff)) $(((v >> 16) & 0xff)) $(((v >> 24) & 0xff)) >> "$work/refused.bytes"
    done < "$work/refused.txt"
    "$mc" --disassemble --triple=aarch64 < "$work/refused.bytes" 2>/dev/null | grep -v '^\s*\.' | grep -v '^$' | sed 's/^\s*//' > "$work/mnemonics.txt"
    if [ "$(wc -l < "$work/mnemonics.txt")" -eq "$(wc -l < "$work/refused.txt")" ]; then
      echo "arm64 p0 histogram: mnemonics from $mc ($("$mc" --version 2>/dev/null | head -1))"
      awk 'NR==FNR { m[FNR]=$0; next } { printf "arm64 p0 histogram: refusal %s %s %s %s\n", $1, $2, $3, m[FNR] }' "$work/mnemonics.txt" "$work/refused.txt"
    else
      echo "arm64 p0 histogram: $mc printed $(wc -l < "$work/mnemonics.txt") line(s) for $(wc -l < "$work/refused.txt") word(s), so no mnemonic is printed rather than a misaligned one"
    fi
  fi
else
  echo "arm64 p0 histogram: no disassembler found - looked for llvm-mc-14, llvm-mc-15, llvm-mc-16, llvm-mc-17 and llvm-mc on PATH, and for $HOME/llvm/usr/bin/llvm-mc - so the refused words are printed without mnemonics"
fi

executed_forms=$(sed -n 's/^p0h form [0-9]* \(.*\) translates$/\1/p' "$log" | tr '\n' ',' | sed 's/,$//')
refused_forms=$(sed -n 's/^p0h form [0-9]* \(.*\) refused$/\1/p' "$log" | tr '\n' ',' | sed 's/,$//')
echo "arm64 p0 histogram: instructions $instructions translated $translated refused $refused blocks_run $block_executions distinct_blocks $distinct_blocks forms_executed $forms_executed of $forms_table top10 $top10 ($top10_percent%)"
echo "arm64 p0 histogram: the translated path runs $path_translated instruction(s) inside a block and $path_fell_back as fallback(s)"
echo "arm64 p0 histogram: refused forms in the executed stream: ${refused_forms:-none}; translated forms: ${executed_forms:-none}"
echo "arm64 p0 histogram: the reference executes 0xa9031d86 as stp_x_off, which the translator translates, so the trap that named it is not the interpreter refusing the instruction"

if [ "$failures" -ne 0 ]; then
  echo "arm64 p0 histogram: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 p0 histogram: one iteration of the P0 case, stepped by the interpreter and counted against the translator's own decode per instruction, with both engines executing the same number of instructions"
