#!/usr/bin/env bash
# B3 linked probe: a C++ throw caught across three guest frames, run end to end on the local loader and interpreter
# example. This is not a gate row: linking a C++ runtime needs a zig toolchain, which the gate does not fetch, so
# it is a separate run and the entry that records it says so (docs/DECISIONS.md entry 217).
#
# The expected results are the fixture's own arithmetic, not the run's output: frames_outer returns v * 100 + 7 for
# a caught int and -1 when nothing is thrown (fixtures/arm64/b3frames/frames.cpp).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=target/b3-linked
mkdir -p "$work"

zig=${ZIG:-}
if [ -z "$zig" ]; then zig=$(command -v zig || true); fi
if [ -z "$zig" ] || [ ! -x "$zig" ]; then
  echo "b3 linked: no zig to link a C++ runtime with; set ZIG to a zig binary"
  exit 1
fi
echo "b3 linked: zig $("$zig" version) at $zig"

"$zig" c++ -target aarch64-linux-gnu -shared -fPIC -O2 -o "$work/frames.so" fixtures/arm64/b3frames/frames.cpp
so=$work/frames.so
echo "b3 linked: $so sha256 $(sha256sum "$so" | cut -d' ' -f1), $(wc -c < "$so") bytes"

# The symbol table is read once into a file: a reader that quits early would send the writer a SIGPIPE, and with
# pipefail that would end the script.
readelf -sW "$so" > "$work/syms.txt"
symbol() { awk -v want="$1" '$8 == want { print $2; exit }' "$work/syms.txt"; }
# The address is printed without the table's zero padding, so it reads the same as the addresses a run prints.
at() { printf '0x%x' "0x$(symbol "$1")"; }
entry=$(at frames_outer)
throw_site=$(at __cxa_throw)
begin=$(at __cxa_begin_catch)
personality=$(at __gxx_personality_v0)
step=$(at _ZN9libunwind17DwarfInstructionsINS_17LocalAddressSpaceENS_15Registers_arm64EE13stepWithDwarfERS1_RKmmRS2_Rbb)
echo "b3 linked: frames_outer $entry, __cxa_throw $throw_site, __cxa_begin_catch $begin, personality $personality, stepWithDwarf $step"
# The three frames are separate functions in the linked object, each with its own extent: the crossing claim rests
# on the object carrying them, not on the source writing them.
grep -E "frames_(inner|middle|outer)" "$work/syms.txt" | awk '!seen[$8]++ { print "b3 linked: frame " $8 " at 0x" $2 ", " $3 " bytes" }' 

cargo build -q -p anyandroid-loader --example elfrun
run() { ./target/debug/examples/elfrun "$so" 0x0 0x0 --entry "$entry" --tls 0x100 --trace-imports --arg0 "$1" "${@:2}"; }

check() { # n expected-x0
  out=$(run "$1" 2>&1 || true)
  echo "b3 linked: arg0 $1 $(echo "$out" | tail -1)"
  case "$out" in
    *"stopped at 0x0 after"*"x0 $2"*) ;;
    *) echo "b3 linked: arg0 $1 did not return $2"; echo "$out" | tail -5; exit 1 ;;
  esac
}

# One payload, then a second one: the catch's arithmetic is what makes the two different.
check 1 0x6b
check 3 0x133

# The no-throw control: frames_inner returns -1 as an int, which reaches x0 as 0xffffffff, so nothing is thrown and
# the throw entry must never be watched.
out=$(run 0 --watch="$throw_site" 2>&1 || true)
echo "b3 linked: arg0 0 $(echo "$out" | tail -1)"
case "$out" in
  *"stopped at 0x0 after"*"x0 0xffffffff"*) ;;
  *) echo "b3 linked: the no-throw control did not return -1"; echo "$out" | tail -5; exit 1 ;;
esac
case "$out" in
  *"watch: pc $throw_site"*) echo "b3 linked: the no-throw control entered __cxa_throw"; exit 1 ;;
esac
echo "b3 linked: the no-throw control never entered __cxa_throw"

# The frame crossing, from the unwinder's own step routine: it is entered once per frame it walks, so its count is
# the trace of how far the unwind went, and a catch in the throw's own frame could not reach it.
out=$(run 1 --watch="$step" --watch="$personality" --watch="$begin" 2>&1 || true)
walked=$(echo "$out" | grep -c "^watch: pc $step" || true)
entered=$(echo "$out" | grep -c "^watch: pc $personality" || true)
echo "b3 linked: the unwinder stepped $walked frames and the personality was entered $entered times for one throw"
echo "$out" | grep -E "^watch: pc ($personality|$begin)" | sed 's/^/b3 linked: /'
if [ "$walked" -lt 6 ]; then
  echo "b3 linked: fewer frame steps than a crossing needs, so the crossing is not shown"
  exit 1
fi
case "$out" in
  *"watch: pc $begin"*) ;;
  *) echo "b3 linked: __cxa_begin_catch was never entered"; exit 1 ;;
esac
echo "b3 linked: the throw crossed the frames and a catch handler ran"
