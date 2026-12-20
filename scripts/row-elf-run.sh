#!/usr/bin/env bash
# Executing a mapped AArch64 fixture (docs/DECISIONS.md entry 188).
#
# The fixture's `entry` calls `answer` through the pointer the ABS64 relocation fills and adds the value the
# RELATIVE relocation fills, so its answer is 42 plus (base + 0x1000). Running it at base 0 and again at base
# 0x10000 is what tells an address from an offset: the answer must move by exactly the base, and the PC-relative
# references to the data must stay correct without moving at all.
#
# The third slot is the import the object does not define. The runner refuses to execute an image carrying a
# deferred relocation unless it is told to, and when it is told to, the call through that slot jumps to address
# 0 and the run fails loudly instead of returning a plausible number.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "elf-run" "runs an ELF object built by the host toolchain"
cd "$(dirname "$0")/.."
export PATH="$HOME/llvm/usr/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
DIR=target/elf-run
mkdir -p "$DIR"
python3 fixtures/arm64/elf/make.py "$DIR/call.so" --shape call
cargo build -q -p anyandroid-loader --example elfrun

status=0
./target/debug/examples/elfrun "$DIR/call.so" 0x0 0x800 --allow-deferred | tee "$DIR/base0.txt"
./target/debug/examples/elfrun "$DIR/call.so" 0x10000 0x800 --allow-deferred | tee "$DIR/base10000.txt"

low=$(awk '/^stopped at/{print $NF}' "$DIR/base0.txt")
high=$(awk '/^stopped at/{print $NF}' "$DIR/base10000.txt")
[ "$low" = "0x102a" ] && echo "elf-run: at base 0 the fixture returned 0x102a, which is 42 plus 0x1000" || { echo "elf-run: at base 0 the fixture returned $low, not 0x102a"; status=1; }
[ "$high" = "0x1102a" ] && echo "elf-run: at base 0x10000 it returned 0x1102a, which is 42 plus 0x11000" || { echo "elf-run: at base 0x10000 the fixture returned $high, not 0x1102a"; status=1; }
if [ "$((high - low))" -eq 65536 ]; then
  echo "elf-run: the two answers differ by 0x10000, exactly the base, so the relocated pointer moved with the image"
else
  echo "elf-run: the answers differ by $((high - low)), not by the base"
  status=1
fi
steps_low=$(awk '/^stopped at/{print $5}' "$DIR/base0.txt")
steps_high=$(awk '/^stopped at/{print $5}' "$DIR/base10000.txt")
[ "$steps_low" = "$steps_high" ] && echo "elf-run: both runs took $steps_low steps, so the same path ran at both bases" || { echo "elf-run: the runs took $steps_low and $steps_high steps"; status=1; }
if [ "$status" -ne 0 ]; then
  exit 1
fi

set +e
./target/debug/examples/elfrun "$DIR/call.so" 0x0 0x800 > "$DIR/refused.txt" 2>&1
refused_status=$?
set -e
cat "$DIR/refused.txt"
if [ "$refused_status" -ne 3 ] || ! grep -q '^refused: 1 relocation(s) name a symbol this object does not define' "$DIR/refused.txt"; then
  echo "elf-run: an image with a deferred relocation was not refused"
  exit 1
fi
echo "elf-run: an image carrying a deferred relocation is refused before it runs, by name"

# A thread-local-storage descriptor is the relocation a linked C++ runtime brings in (docs/DECISIONS.md entry 205).
# The loader can write its static form, but only when it is given a thread's block offset: without one it refuses
# by name rather than filling the slot, because a slot holding zero is indistinguishable from a variable resolved
# at offset zero (entry 206).
python3 fixtures/arm64/elf/make.py "$DIR/tls.so" --shape tls > "$DIR/tls-make.txt"
set +e
./target/debug/examples/elfrun "$DIR/tls.so" 0x0 0x800 > "$DIR/tls.txt" 2>&1
tls_status=$?
set -e
cat "$DIR/tls.txt"
if [ "$tls_status" -ne 1 ] || ! grep -q 'MissingTlsContext { at: 8216, name: "" }' "$DIR/tls.txt"; then
  echo "elf-run: a descriptor without a TLS context was not refused by name"
  exit 1
fi
echo "elf-run: a thread-local descriptor without a TLS context is refused by name, not filled"

set +e
./target/debug/examples/elfrun "$DIR/tls.so" 0x0 0x800 --tls 0x100 > "$DIR/tls-ctx.txt" 2>&1
tls_ctx_status=$?
set -e
cat "$DIR/tls-ctx.txt"
if ! grep -q '^thread-local descriptors applied 1,' "$DIR/tls-ctx.txt"; then
  echo "elf-run: the descriptor was not applied when a TLS context was given"
  exit 1
fi
if [ "$tls_ctx_status" -ne 3 ] || ! grep -q '^refused: 1 relocation(s) name a symbol this object does not define' "$DIR/tls-ctx.txt"; then
  echo "elf-run: with the descriptor applied the image did not reach the deferred import"
  exit 1
fi
echo "elf-run: with a TLS context the descriptor is written and the image reaches its deferred import"

# And the descriptor has to be executable, not merely written: a compiler's access sequence calls the resolver
# word unconditionally, so a zero there is a jump to zero rather than a static form (docs/DECISIONS.md entry 207).
# The loader installs a two-instruction resolver that returns the argument, the fixture runs the compiler's own
# sequence, and the answer is the thread pointer plus the block offset plus the addend.
set +e
./target/debug/examples/elfrun "$DIR/tls.so" 0x0 0x800 --tls 0x100 --allow-deferred > "$DIR/tls-run.txt" 2>&1
tls_run_status=$?
set -e
cat "$DIR/tls-run.txt"
tls_answer=$(awk '/^stopped at/{print $NF}' "$DIR/tls-run.txt")
if [ "$tls_run_status" -ne 0 ] || [ "$tls_answer" != "0x1118" ]; then
  echo "elf-run: the descriptor access returned $tls_answer, not 0x1118 (thread pointer 0x1000, block offset 0x100, addend 0x18)"
  exit 1
fi
echo "elf-run: the compiler's descriptor access runs and returns 0x1118, the thread pointer plus the offset"

# An import is a name the caller has to answer for. A binding the caller supplies is written into the slot, a name
# the object does not import is refused rather than ignored, and what is left over is reported by name
# (docs/DECISIONS.md entry 208).
set +e
./target/debug/examples/elfrun "$DIR/tls.so" 0x0 0x800 --tls 0x100 --import outside=0x1234 --allow-deferred > "$DIR/import-bound.txt" 2>&1
bound_status=$?
./target/debug/examples/elfrun "$DIR/tls.so" 0x0 0x800 --tls 0x100 --import notanimport=0x1 --allow-deferred > "$DIR/import-unknown.txt" 2>&1
unknown_status=$?
set -e
cat "$DIR/import-bound.txt"
cat "$DIR/import-unknown.txt"
if [ "$bound_status" -ne 0 ] || ! grep -q '^imports bound 1, still deferred 0' "$DIR/import-bound.txt"; then
  echo "elf-run: a supplied import was not bound"
  exit 1
fi
if [ "$unknown_status" -ne 1 ] || ! grep -q 'UnknownImport { name: "notanimport" }' "$DIR/import-unknown.txt"; then
  echo "elf-run: a binding for a name the object does not import was not refused"
  exit 1
fi
echo "elf-run: a supplied import is bound and a name the object does not import is refused by name"

# A fixture-only tracing mode: every import the object does not define is bound to its own slot, a name this runner
# can serve is served over the guest's own memory, and a name it cannot serve is a trap by name rather than a zero
# (docs/DECISIONS.md entry 209). The default stays strict, which the refusal above already asserts.
set +e
./target/debug/examples/elfrun "$DIR/call.so" 0x0 0x800 --entry 0x3c --trace-imports > "$DIR/trace.txt" 2>&1
trace_status=$?
set -e
cat "$DIR/trace.txt"
if [ "$trace_status" -ne 4 ] || ! grep -q '^trap: outside at 0xffff0000' "$DIR/trace.txt"; then
  echo "elf-run: a traced import this runner cannot serve did not trap by name"
  exit 1
fi
echo "elf-run: a traced import this runner cannot serve traps by name instead of returning zero"

set +e
./target/debug/examples/elfrun "$DIR/call.so" 0x10000 0x800 --entry 0x3c --allow-deferred > "$DIR/import.txt" 2>&1
import_status=$?
set -e
cat "$DIR/import.txt"
if [ "$import_status" -eq 0 ] || ! grep -q 'TRAP at 0x0' "$DIR/import.txt"; then
  echo "elf-run: calling through the deferred slot did not fail loudly"
  exit 1
fi
echo "elf-run: allowed past the refusal, the call through the deferred slot jumps to 0 and the run fails instead of answering"
