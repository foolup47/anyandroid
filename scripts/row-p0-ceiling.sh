#!/usr/bin/env bash
# P0's interpreter ceiling, measured on the object's own code (docs/DECISIONS.md entry 615).
#
# What this row is for, and what it deliberately does not do: it measures and records, it does not judge. The threshold the
# number is read against is asserted on a named machine, not on a shared runner, because a red gate on a noisy host is how a
# timing row stops being read. What this row does assert is the method: the run must complete, every iteration must appear in
# the log as a raw line, and the summary must be recomputable from those lines - which is what scripts/p0-timing.sh refuses a
# run without.
#
# The workload is `mbedtls_des3_crypt_ecb`: 2792 bytes of the object's own code, no branch into .plt and no adrp into any
# writable data section (entry 621 measured it: the body's 48 adrp all land inside .rodata), so no GOT slot stands behind the
# figure. It is a ceiling - nothing executes faster than the interpreter steps - and
# the entry says so wherever the number is quoted.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
work=target/p0-ceiling
mkdir -p "$work"

apk_rc=0
bash scripts/a5-apk.sh > "$work/apk.txt" 2>&1 || apk_rc=$?
if [ "$apk_rc" -eq 3 ]; then
  echo "p0 ceiling: skipped unexpectedly: the pinned APK could not be fetched, which is an environment:"; tail -3 "$work/apk.txt"; exit 0
elif [ "$apk_rc" -ne 0 ]; then
  echo "p0 ceiling: FAILED: the pinned APK came back as other bytes (exit $apk_rc), so the pinned input changed under us:"; tail -3 "$work/apk.txt"; exit 1
fi
apk=${A5_CACHE:-$HOME/.cache/a5}/net.minetest.minetest_5180001.apk
python3 - "$apk" "$work" <<'PY'
import sys, zipfile
apk, work = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    data = z.read('lib/arm64-v8a/libluanti.so')
open(work + '/libluanti.so', 'wb').write(data)
print("p0 ceiling: libluanti.so %d bytes out of the pinned APK" % len(data))
PY
python3 scripts/p0-image.py "$work/libluanti.so" "$work/image.bin" | sed 's/^/p0 ceiling: /'

bash scripts/p0-timing.sh "$work/timing.log" des3-crypt-ecb "$work/image.bin" 0x10b5890 0x10 20 \
  0x1380000 0x1381000 0x1382000 | sed 's/^/p0 ceiling: /'
grep -E '^p0-timing (kernel|cpu_model|cpu_model_source|cores|cgroup_cpu_max|median_nanos|min_nanos|steps_per_iteration|guest_instructions_per_second)' "$work/timing.log" | sed 's/^/p0 ceiling: /'

# The control: the same function, out of the same APK, compiled for this host, called through this tree's own loader in the
# same run. Without it a slow interpreter and a slow host are the same reading (docs/DECISIONS.md entry 617).
python3 - "$apk" "$work" <<'PY2'
import sys, zipfile
apk, work = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    open(work + '/libluanti-x86_64.so', 'wb').write(z.read('lib/x86_64/libluanti.so'))
    # The C++ runtime beside it: the object names libc++_shared.so in DT_NEEDED and the loader looks for a needed module
    # next to the object it is loading (docs/DECISIONS.md entry 617).
    open(work + '/libc++_shared.so', 'wb').write(z.read('lib/x86_64/libc++_shared.so'))
print("p0 ceiling: the x86_64 object is out of the pinned APK")
PY2
shim=${ANYANDROID_SHIM:-}
if [ -z "$shim" ]; then
  if [ "$platform" = "Linux" ]; then
    shim=target/debug/libanyandroid_shim.so
    [ -f "$shim" ] || bash scripts/build-shim.sh > "$work/shim-build.txt" 2>&1 || { echo "p0 ceiling: the shim could not be built, so the native control cannot run:"; tail -3 "$work/shim-build.txt"; exit 1; }
  else
    # Both streams into one capture and the path from the last line only on success: `| tail -1` discarded the status and
    # every word but the last, so a broken DLL build made this row red later without saying why (docs/DECISIONS.md entry 745).
    dll_capture=$(bash scripts/build-shim-dll.sh 2>&1) || dll_rc=$?
    dll_rc=${dll_rc:-0}
    if [ "$dll_rc" -ne 0 ]; then
      echo "p0 ceiling: the DLL did not build (exit $dll_rc), so the native control cannot run. Its own words:"
      printf '%s\n' "$dll_capture" | sed 's/^/p0 ceiling:   /'
      exit 1
    fi
    shim=$(printf '%s\n' "$dll_capture" | tail -1)
    [ -f "$shim" ] || { echo "p0 ceiling: the DLL build exited 0 and named $shim, which is not a file; its own words:"; printf '%s\n' "$dll_capture" | sed 's/^/p0 ceiling:   /'; exit 1; }
  fi
fi
# zlib by the same search the value row uses, on every platform: the P0 row used to guess a Linux path, so on Windows it
# exported an empty ANYANDROID_ZLIB and the object's DT_NEEDED for libz.so resolved to nothing (docs/DECISIONS.md entry 619).
. "$(dirname "$0")/find-zlib.sh"
zlib=${ANYANDROID_ZLIB:-}
if [ -z "$zlib" ]; then
  if find_zlib "p0 ceiling"; then
    zlib=$ZLIB
    echo "p0 ceiling: zlib is $zlib, $ZLIB_KIND"
  else
    echo "p0 ceiling: FAILED: this host has no zlib its own loader can load, and the x86_64 object asks for libz.so, so the control cannot load. The attempts above are the whole list it tried."
    exit 1
  fi
fi
echo "p0 ceiling: the native control loads $work/libluanti-x86_64.so with shim ${shim:-none} and zlib ${zlib:-none}"
native_rc=0
# One native call is a fraction of a microsecond, which is the timer's granularity on some hosts: the Windows run read a
# native median of 500 ns quantized at 100 ns, which made the minimum statistic an artefact of the clock rather than a
# property of the interpreter (docs/DECISIONS.md entry 620). An iteration therefore times a batch of calls and the per-call
# figure is derived from the batch, so the number is the host's.
ANYANDROID_SHIM="$shim" ANYANDROID_ZLIB="$zlib" cargo run -q --release -p anyandroid-native --example p0_control -- \
  "$work/libluanti-x86_64.so" mbedtls_des3_crypt_ecb 20 200 > "$work/native.log" 2>&1 || native_rc=$?
if [ "$native_rc" -ne 0 ] || ! grep -q '^p0 native median_nanos_per_call ' "$work/native.log"; then
  echo "p0 ceiling: the native control did not run, and this is the last of what it said:"
  tail -5 "$work/native.log" | sed 's/^/p0 ceiling: /'
  exit 1
fi
native_raw=$(grep -c '^p0 native raw iteration ' "$work/native.log" || true)
# Both sides are recomputed here from their own raw lines, and every ratio is printed with the two numbers it was computed
# from, so a reader divides the printed figures and gets the printed ratio (docs/DECISIONS.md entries 617 and 620).
guest_median=$(sed -n 's/^p0 raw iteration [0-9]* steps [0-9]* nanos \([0-9]*\)/\1/p' "$work/timing.log" | sort -n | awk '{a[NR]=$1} END {print a[int(NR/2)+1]}')
guest_min=$(sed -n 's/^p0 raw iteration [0-9]* steps [0-9]* nanos \([0-9]*\)/\1/p' "$work/timing.log" | sort -n | head -1)
# The native side's raw lines carry a batch total and the batch size; the per-call figure is the quotient.
per_call="$work/per-call.txt"
sed -n 's/^p0 native raw iteration [0-9]* calls \([0-9]*\) nanos \([0-9]*\)/\2 \1/p' "$work/native.log" | awk '{ if ($2 > 0) printf "%.6f\n", $1 / $2 }' > "$per_call"
native_median=$(sort -n "$per_call" | awk '{a[NR]=$1} END {print a[int(NR/2)+1]}')
native_min=$(sort -n "$per_call" | head -1)
batch=$(sed -n 's/^p0 native calls_per_iteration //p' "$work/native.log" | head -1)
grep -E '^p0 native (host|object|symbol_kind|symbol_address|calls_per_iteration|median_nanos_per_call|min_nanos_per_call|calls_per_second)' "$work/native.log" | sed 's/^/p0 ceiling: /'
printf 'p0 ceiling: raw lines %s on the native side at %s calls each; guest median %s ns per iteration, native median %.3f ns per call, guest min %s ns, native min %.3f ns, all recomputed here from the raw lines\n' "$native_raw" "$batch" "$guest_median" "$native_median" "$guest_min" "$native_min"
echo "p0 ceiling: the ratio is a time ratio - guest nanoseconds per iteration over native nanoseconds per call - and the two"
echo "p0 ceiling: instruction counts are not comparable because the instruction sets differ"
awk -v g="$guest_median" -v n="$native_median" -v gm="$guest_min" -v nm="$native_min" 'BEGIN { printf "p0 ceiling: slowdown_of_medians %.2f (guest median %s ns / native median %.3f ns)\n", g / n, g, n; printf "p0 ceiling: slowdown_of_mins %.2f (guest min %s ns / native min %.3f ns)\n", gm / nm, gm, nm }'
# The paired statistic as well: for each iteration, its guest time over its native time, then the median of those ratios.
# It is a different number from the ratio of the medians and is labelled as what it is.
paste <(sed -n 's/^p0 raw iteration \([0-9]*\) steps [0-9]* nanos \([0-9]*\)/\1 \2/p' "$work/timing.log") \
      <(sed -n 's/^p0 native raw iteration \([0-9]*\) calls \([0-9]*\) nanos \([0-9]*\)/\1 \3 \2/p' "$work/native.log") |
  awk '$1 == $3 && $4 > 0 && $5 > 0 { printf "%.6f\n", $2 / ($4 / $5) }' | sort -n |
  awk '{a[NR]=$1} END { if (NR > 0) printf "p0 ceiling: slowdown_median_of_paired_ratios %.2f over %d paired iterations\n", a[int(NR/2)+1], NR; else print "p0 ceiling: no iteration was paired on both sides, so the paired statistic is not printed" }'
# The row has to be able to fail for the reason it names: point the zlib at a path that does not exist and require the
# control to refuse with libz named. A row that cannot be reddened this way cannot tell a working control from a broken one
# (docs/DECISIONS.md entry 619). This assertion was dropped by a rewrite of this block in entry 620 and restored in the same
# bundle once it was noticed; entry 620 records that, because a bundle whose diff removes an assertion has to say so.
mut_rc=0
ANYANDROID_SHIM="$shim" ANYANDROID_ZLIB="$work/no-such-libz.so" cargo run -q --release -p anyandroid-native --example p0_control -- \
  "$work/libluanti-x86_64.so" mbedtls_des3_crypt_ecb 1 1 > "$work/native-mutation.log" 2>&1 || mut_rc=$?
if [ "$mut_rc" -eq 0 ]; then
  echo "p0 ceiling: FAILED: the control accepted a zlib path that does not exist, so this row cannot tell a working control from a broken one"
  exit 1
fi
if ! grep -qi 'libz' "$work/native-mutation.log"; then
  echo "p0 ceiling: FAILED: the control refused a missing zlib without naming libz, so the failure does not say what is missing:"
  tail -3 "$work/native-mutation.log" | sed 's/^/p0 ceiling: /'
  exit 1
fi
echo "p0 ceiling: the missing-zlib mutation was refused and named the module: $(grep -im1 'libz' "$work/native-mutation.log")"
echo "p0 ceiling: the figures above are this host's, from $work/timing.log and $work/native.log, and the threshold is not asserted here"
