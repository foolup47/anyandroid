#!/usr/bin/env bash
# P0's interpreter ceiling, measured on the object's own code (docs/DECISIONS.md entry 615).
#
# What this row is for, and what it deliberately does not do: it measures and records, it does not judge. The threshold the
# number is read against is asserted on a named machine, not on a shared runner, because a red gate on a noisy host is how a
# timing row stops being read. What this row does assert is the method: the run must complete, every iteration must appear in
# the log as a raw line, and the summary must be recomputable from those lines - which is what scripts/p0-timing.sh refuses a
# run without.
#
# The workload is `mbedtls_des3_crypt_ecb`: 2792 bytes of the object's own code, no branch into .plt and no adrp into any data
# section, so no GOT slot stands behind the figure. It is a ceiling - nothing executes faster than the interpreter steps - and
# the entry says so wherever the number is quoted.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
work=target/p0-ceiling
mkdir -p "$work"

bash scripts/a5-apk.sh > "$work/apk.txt" 2>&1 || { echo "p0 ceiling: the pinned APK is not available:"; tail -3 "$work/apk.txt"; exit 1; }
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
grep -E '^p0-timing (kernel|cpu_model|cores|cgroup_cpu_max|median_nanos|min_nanos|steps_per_iteration|guest_instructions_per_second)' "$work/timing.log" | sed 's/^/p0 ceiling: /'
echo "p0 ceiling: the figures above are this host's, from $work/timing.log, and the threshold is not asserted here"
