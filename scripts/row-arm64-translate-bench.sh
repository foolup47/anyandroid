#!/usr/bin/env bash
# P0 through the translator, against the interpreter, in one run (docs/DECISIONS.md entry 623).
#
# Why this row exists before any coverage work: every later measurement has to be the same measurement. The six numbers
# that decide whether the translator is on track - the translated fraction, the block count, the average block length, the
# cache hits and misses, and the two medians - are printed here on one line, so four changes from now can be compared
# without anyone reconstructing them from prose.
#
# What the row asserts is the method, not the number: the run completed, both engines printed one raw line per iteration,
# the medians it prints are recomputable from those raw lines, and the translated fraction is printed beside the ratio. A
# ratio whose fraction is low is a hybrid's ratio, and the line says so: at 5% coverage it measures the register sync and
# the refusal path, at 50% a mix, and only above about 90% is it the translator's number (docs/DECISIONS.md entry 623).
#
# The workload is the P0 case: `mbedtls_des3_crypt_ecb` out of the pinned APK, at 0x10b5890, with the same three zeroed
# scratch buffers and the same link-register stop the ceiling row uses, so the two rows measure the same call.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-translate
mkdir -p "$work"
failures=0
fail() { echo "arm64 translate bench: FAILED: $1"; failures=$((failures + 1)); }
iterations=20

if [ ! -f "$work/image.bin" ]; then
  # Every attempt's own words, not the last three lines: fetch.sh prints one line per attempt precisely so a failure is
  # diagnosable from the job log, and `tail -3` cut attempts 1 to 3 off the log while the fetch's own message said they
  # were above (docs/DECISIONS.md entry 675). The whole trace is printed, and its path is named so a reader can open it.
  apk_rc=0
  bash scripts/a5-apk.sh > "$work/apk.txt" 2>&1 || apk_rc=$?
  if [ "$apk_rc" -eq 3 ]; then
    echo "arm64 translate bench: skipped: the pinned APK could not be fetched, which is an environment; the fetch trace from $work/apk.txt follows:"
    cat "$work/apk.txt"
    exit 0
  elif [ "$apk_rc" -ne 0 ]; then
    echo "arm64 translate bench: FAILED: the pinned APK came back as other bytes (exit $apk_rc), so the pinned input changed under us; the fetch trace from $work/apk.txt follows:"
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
    echo "arm64 translate bench: the image could not be built:"; tail -3 "$work/image.txt"; exit 1; }
fi

log="$work/run.log"
if ! cargo run -q --release -p anyandroid-arm64 --example p0_translate -- \
    "$work/image.bin" 0x10b5890 0x10 20 0x1380000 0x1381000 0x1382000 > "$log" 2>&1; then
  tail -5 "$log" | sed 's/^/arm64 translate bench: /'
  echo "arm64 translate bench: verdict - the run did not complete"
  exit 1
fi

field() { sed -n "s/^p0t $1 //p" "$log" | head -1; }
interp_raw=$(grep -c '^p0t interpreter raw iteration ' "$log" || true)
trans_raw=$(grep -c '^p0t translated raw iteration ' "$log" || true)
if [ "$interp_raw" -ne "$iterations" ] || [ "$trans_raw" -ne "$iterations" ]; then
  fail "the run printed $interp_raw interpreter and $trans_raw translated raw lines where $iterations of each are owed, so the medians below are not over the run they claim"
fi

translated=$(field translated_instructions)
fell_back=$(field fell_back_instructions)
blocks=$(field blocks_run)
fraction=$(field translated_fraction)
cache_line=$(grep -m1 '^p0t cache hits ' "$log" || true)
hits=$(awk '{print $4}' <<< "$cache_line")
misses=$(awk '{print $6}' <<< "$cache_line")
interp_median=$(field interpreter_median_nanos)
trans_median=$(field translated_median_nanos)

# The medians, recomputed from the raw lines: a summary a reader cannot reproduce is a claim, not a measurement.
recomputed_interp=$(sed -n 's/^p0t interpreter raw iteration [0-9]* nanos \([0-9]*\)/\1/p' "$log" | sort -n | awk '{a[NR]=$1} END {print a[int(NR/2)+1]}')
recomputed_trans=$(sed -n 's/^p0t translated raw iteration [0-9]* nanos \([0-9]*\)/\1/p' "$log" | sort -n | awk '{a[NR]=$1} END {print a[int(NR/2)+1]}')
if [ "$recomputed_interp" != "$interp_median" ] || [ "$recomputed_trans" != "$trans_median" ]; then
  fail "the printed medians ($interp_median, $trans_median) are not the medians of the raw lines ($recomputed_interp, $recomputed_trans)"
fi

avg=$(awk -v t="$translated" -v b="$blocks" 'BEGIN { if (b > 0) printf "%.2f", t / b; else print "0" }')
ratio=$(awk -v i="$interp_median" -v t="$trans_median" 'BEGIN { if (t > 0) printf "%.3f", i / t; else print "0" }')
kind=$(awk -v f="$fraction" 'BEGIN { if (f >= 0.90) print "translator"; else if (f >= 0.50) print "mix"; else print "hybrid - the register sync and the refusal path, not the translator" }')
# The host beside the nanoseconds, for the reason the block micro row gives (docs/DECISIONS.md entry 699).
echo "arm64 translate bench: host $(uname -srm 2>/dev/null || echo unknown) $(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo 2>/dev/null | head -1)"
echo "arm64 translate bench: fraction $fraction blocks $blocks avg_block_instructions $avg cache_hits $hits cache_misses $misses interpreter_median_ns $interp_median translated_median_ns $trans_median interpreter_over_translated $ratio ($kind)"
echo "arm64 translate bench: translated $translated instruction(s), fell back $fell_back, over $iterations iterations of the P0 case at 0x10b5890"

if [ -z "${fraction:-}" ] || [ -z "${interp_median:-}" ] || [ -z "${trans_median:-}" ]; then
  fail "the run did not print a fraction or a median, so the line above is not a measurement"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 translate bench: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 translate bench: both engines ran in one process over the same image, the medians are recomputable from the raw lines, and the ratio is labelled by the fraction it was measured at"
